# Searching for improvements over v115

The experimental player asks the fixed v115 policy for its move, scores alternative legal moves on sampled futures, then replans after the real game advances. The benchmark opponent stays on v115. The experimental host is separate from the archived executable named `actor`.

Play vs AI defaults to the [browser implementation of guide-long](../../../../ironsmith-duel-ai/README.md). It shares the weights and decision thresholds with the frozen research player. Sampling seeds, search limits and checkpoint boundaries differ, so the benchmark below measures the research player only. Request `v115` explicitly through the engine API to play the original policy.

## What counts as a win

The schedule is fixed in [jepa_campaign.py](jepa_campaign.py). Each deal is played twice. The decks, opening random seed and first player stay fixed while the challenger changes seats. A challenger win counts one. Draws, incomplete games and engine errors count zero. Confidence intervals bootstrap whole deals with both seats together. Rotations can share decklists, so those intervals describe the tested schedule.

| Panel | Games | Use |
| --- | ---: | --- |
| Development | 96 | Try ideas on training decklists |
| Validation | 118 | Compare generalization to held-out lists in five formats |
| Confirmation | 236 | Test one frozen policy against v115 on two fresh rotations |

The final target requires at least **166 outright wins**. Confirmation uses the same pool of 118 mainboards as validation with new matchups and new shuffles. Generating its schedule does not play the games. A missed confirmation would require a new, independent panel to test a revised challenger. Keep an earlier panel with its reported score.

The first frozen challenger is the archived `guide-long` configuration. It won 77 of 118 validation games, rescuing 22 baseline losses and giving up four wins. The validation split was used for selection. The player uses two ordinary value networks, two JEPA networks and the paired evaluator. Its sampled search has width three and a budget of 144 decisions. This historical version predates the simulation limits described below. One validation game took 7,283 seconds under concurrent load.

The [confirmation runner](jepa_confirm.py) checks the validation audit, source hashes, binary, weights and schedule before play. It locks the assignment in `confirm/frozen.json` and duplicates the lock in the results directory. Each seat gets a separate process and a new player. The run produces a score only after both seats of every deal have been played. The auditor independently replays all completed games through the original native actor and checks the number of prompts, decision fingerprints, terminal turn, life totals and winner.

In the first confirmation, guide-long won **144 of 236 games (61.0%)** with a 95% paired bootstrap interval of 56.8% to 65.3%. All 236 outcomes were verified. No further player is tested on that schedule. A second schedule, `confirm2`, was fixed before the new searches. Each deck appears once per round within its original file and format. Random matchings exclude every unordered matchup in the original test pairing, validation and first confirmation. The new random seeds start at 180000000 and 181000000. The win threshold, game count and replay requirements are unchanged.

### How much does the latent prediction loss contribute to Guide Long?

The [controlled fit](jepa_guide_control.py) first reproduced all seven Guide Long networks exactly. For the comparison it retained the training positions, outcome targets, pairwise objective, seeds and batch order while removing the linked future targets. Removing that objective makes each of the two predictive position networks identical to its corresponding ordinary network. The control uses each ordinary network twice to preserve the averaging rule. It retrains the three race networks without the future targets.

The [paired comparison](jepa_guide_report.py) checks the 192 teacher trajectories and both sets of weights. It requires identical settings for the v6 search and the same 118 validation games against v115. The report replays each completed game natively in a separate directory so it can preserve the original selection audit. Its effect is Guide Long's win rate minus the control's, with a paired interval resampling 59 deals. This panel was used to select Guide Long, so the contrast is exploratory. The independent confirmation is reserved for a frozen challenger.

```sh
PYTHONPATH="$run/v132:$run/v81:$PYTHONPATH" python3 -B "$run/v132/jepa_guide_report.py" "$run" --workers 1 --follow
```

The preliminary count from the saved games was **77 wins with JEPA and 75 without**. The two players made different choices in 60 of 118 games. Guide Long gained four wins and gave up two, an estimated difference of +1.69 percentage points with a paired 95% interval from −2.54 to +5.93. Both players rescued 22 v115 losses. The comparison leaves the effect of the latent loss uncertain. It cannot attribute the entire margin over v115 to JEPA.

The preliminary count uses the archived outcomes while the native replay checks run. The v6 records identify a game by its scheduled index, seed and seat. They omit a separate matchup field that the earlier reporting script expected after replay. For the already running audits only, add `--recover-legacy` to the command above. The [compatibility check](jepa_guide_legacy.py) requires the pre-recorded input hashes, both complete native reports and the exact legacy failure. It checks both reports against a fresh reconstruction from the saved games.

## How the player makes decisions

* [Position evaluation](jepa_position.py) fits two ordinary value networks and two networks with a joint embedding predictive objective. The predictors learn from a moving-average encoder of the same seat's observations two and four turns later. Only the position encoder and win estimate are needed at play time.
* [Paired evaluation](jepa_race.py) learns differences between positions from separate games with the same matchup, seat and turn. Its features include castable cards, blocking coverage and printed card effects. The mixed evaluator uses 65% of the original estimate and 35% of this estimate.
* [Card evaluation](jepa_table.py) learns how to weight a card given the current board. It uses a shared encoder for the acting hand and both players' permanents. A separate sum for each group preserves the number of copies and ignores card order. The encoder learns to predict the same player's future representation two and four turns later. The control network keeps the outcome and matched ranking losses and drops the future objective. Use `--value table` for a 35% blend with the original position model or `--value cards` to test the new model alone.
* [Two-sided evaluation](jepa_dual.py) compares the two players in a single simulated game. A shared encoder processes both views. Swapping the seats reverses the sign of the logit. The training set pairs observations on a turn only when their public resource features agree. The live player has no access to the opponent's actual view. The `opposed` command constructs both views only after replacing hidden cards and future randomness in a conditioned simulation. Use `--value dual` for a 35% blend with the ordinary search or `--value opposed` for the paired model on its own.
* [Recurrent evaluation](jepa_rollforward.py) starts from both sampled perspectives at the actual end of a turn. The [training collector](jepa_boundaries.py) plays every ordered pair of training lists in six formats four times with v115 in both seats. It uses a separate native mode restricted to the training split. A failed game supplies no targets. For the model comparison, four lists in each format are held out, the other eight train the models, and cross-group matches are omitted. Final fits use the entire training pool. Evaluation games never enter this process.
* The recurrent model predicts a win by either player or survival through the next two turns. A residual transition predicts the next pair of representations, up to three times. The JEPA variant aligns each prediction to a moving average of the encoder at that later position. The control has identical outcome, termination and position ranking losses. At inference each step combines a 45% direct estimate and a 55% forecast accounting for early termination. Use `--value round-jepa`, `--value round-control`, `--value rounds` for the ensemble, or `--value round-mix` for a blend with the original evaluator. Joint action searches obtain both views only on resampled branches.
* [The hand model](jepa_posterior.py) learns which unseen cards are more likely to remain in hand. Training uses the collector's labels on training decks. Live predictions use only the visible board, open-list counts, hand size and printed rules. The hand model is optional.
* The [search actor](../cantrip_lab.rs) records choices within a priority window. For a conditioned trial, it replaces unknown cards and the random stream, replays the acting seat's prefix and lets the opponent respond from its sampled hand. Every trial must reproduce the decision and the teacher's move. The [sampler](../coach.rs) preserves the viewer's known cards, randomizes fully known unordered groups, and rejects unsupported hidden zones. It can use cards revealed since the restartable checkpoint to constrain the proposal.
* Each alternative and the teacher share the same sampled game. The [pilot](jepa_turn.py) compares terminal results or acting-seat views at the same turn boundary. It can check a second choice such as a spell's target. That choice must be available with the same visible observation in both sampled games and in play. An unmatched follow-up is discarded.
* Streaming pauses only to search. The native limits of 40 prior decisions in one priority window and 160 decision callbacks per continuation apply to conditioned simulations. Exceeding a simulation budget supplies no win label. Full games retain the separate safety limits in the runner.
* [Attribution](jepa_prefix.py) replays prefixes of interventions in the original actor. It measures what changed when a specific move was added to the previous changes and v115 resumed control. A later move can reverse a gain. The sequence of effects depends on that order.

No game seed, outcome, opponent observation or collector label enters the pilot. The live runner uses the deal seed only to start the engine. It compares unchanged prefixes against independent references on development and validation. Confirmation has no reference input. Only development supports cached forecasts.

For native prompts reached during a multi-card draw, the [research sampler](../coach.rs) can reconstruct the order of the acting player's new cards. The first version matched the new cards to the end of the current hand. The next version also tracks successive hands shown to that player during the current replay step. This covers drawing and casting a spell before the next choice. It uses a sequence only when every decrease in library size matches the number of new hand cards and the proposed pool contains them all. It excludes pinned library slots and opposing hands. Incomplete histories retain the earlier proposal. The simulated observation and v115 choice must still match.

On the two consecutive Brainstorm choices in development deal 4, seat 0, and deal 13, seat 1, the original sampler reproduced 9 of 80 trials. The revised sampler reproduced 80 of 80 using the same 20 salts per choice. These four prompts were selected because they failed during play. This measures sampling reliability on those prompts only. Neither the frozen guide-long player nor its confirmation result changes.

Development deal 37, seat 1, exposed another failure. Brainstorm was drawn, cast and followed by three more draws. The current-hand sampler failed on all 40 attempts. Adding the hand history recovered 10 of 20 attempts at prompt 65 and 11 of 20 at prompt 66. Both versions succeeded on all 80 attempts from the other two deals. These six selected prompts gave 101 of 120 usable forecasts with hand history, compared with 80 of 120 without it.

With the original four search draws at each prompt on deal 37, the history sampler recovered one forecast at prompt 65 and none at 66. A trace of prompt 65 reconstructed the four draws in order on every attempt. In the other three simulations the sampled opponent responded and the choice was never reached. The resources player and both temporal variants kept Bojuka Bog as their first selection and Snuff Out as their second. Selecting Murmuring Mystic at either prompt won the recorded continuation with v115 taking over. These were two opportunities to save one game. All three policies missed both.

The wider replay in `history-choices.py` checks all 148 card-selection searches from the 96 development games. It uses the original v39 planner and follows the archived actions between prompts. Of 46 previously unavailable searches, 37 produced at least one usable forecast and 14 produced two or more. All 102 previously usable searches stayed usable. Eight newly recovered searches and three previously available ones changed the proposed move. In `history-replays.py`, each changed decision was played out twice in the original engine. Both lines kept earlier changes, then used v115 on both sides. One loss became a win and ten wins stayed wins. These counts concern individual choices, some on the same deal. They do not measure the win rate of a player applying all 11 changes.

For the separate depth check, `history-values.py` uses the same 20 proposals per prompt on deal 37, comparing the next turn boundary to two turns further ahead. Pairs of forecasts reuse samples. The search scripts use `v39` ahead of `v57` on the Python path.

On these 21 usable simulations, choosing Murmuring Mystic scored below v115 on average at both depths. At prompt 65 its average score difference was −0.013 at the next boundary and −0.090 two turns later. At prompt 66 it was −0.100 and −0.101 respectively. The short forecast favored the recorded winning change in 3 of 10 and 0 of 11 worlds. The longer forecast favored it in 2 of 10 and 5 of 11. Recomputing every possible two-sample decision with the original margin and minimum gain gave just 3 of 45 and 0 of 55 votes for the change at the short horizon, and 7 of 45 and 2 of 55 at the longer horizon. Those overlapping votes describe one position. A single favorable real continuation cannot establish which choice is best across hidden worlds.

### Action-conditioned Cantrip JEPA

The [card model](jepa_transformer.py) uses the pinned Cantrip transformer body. It reads public card text, numeric features, categorical tokens, and pointers between options and game objects. Only the immutable 64-dimensional text table comes from the earlier Cantrip checkpoint. Each model starts with newly initialized trainable weights.

| Variant | Width | Heads | Layers | Trainable parameters |
| --- | ---: | ---: | ---: | ---: |
| Small | 128 | 4 | 4 | 1,132,676 |
| Medium | 240 | 6 | 6 | 5,259,604 |
| Large | 384 | 8 | 10 | 20,434,564 |
| XL | 544 | 8 | 12 | 47,990,052 |

* The [native training collector](deltas.rs) runs on `train.json` with v115 in both seats. It retains up to six distinct turns by reservoir sampling. Each alternative starts from the same turn checkpoint, replays the teacher up to the same menu and changes exactly one legal action. Both seats use v115 for the remainder. The [collector driver](jepa_deltas.py) checks the first batch against the previously archived teacher trajectories, including every boundary view, turn and terminal result. It verifies the acting player, teacher action and exact visible root of each completed branch.
* The [packer](jepa_card_data.py) omits failed trajectories, deduplicates repeated transitions within a deal and separately counts distinct observations. An intervention supplies two action labels at one root. Later positions remain on the corresponding branch. Targets come from the same seat at the next turn boundary and one round later. A boundary can train the value and representation heads, with a separate marker for the absence of a decision. No label for a future state is supplied after a game ends.
* The [trainer](jepa_card_train.py) mixes up to 48 matchup groups and oversamples paired decisions. Training visits, unique positions, paired actions and winner changes are different counts. Predictions use the contextual option token together with the position embedding and requested horizon. The moving-average target encoder receives no gradients. A second loss predicts the difference between paired future representations. The other objectives fit game outcomes, per-action outcomes, signed paired changes, which action wins on decisive pairs, teacher policy and termination. Use `--weight 0` to omit the latent losses and variance penalty while retaining the architecture and the same outcome supervision.
* In the model comparison, both players' decks must be in the training group or both in the held-out group. Mixed pairs are omitted. Each comparison reports Brier scores and the number of gains and harms ranked correctly on held-out training lists. The final fit uses `--full` to include every training list. Campaign validation and confirmation are independent of both fits.
* The [search adapter](jepa_card_player.py) adds 35% card-transformer value to 65% of the selected evaluator for nonterminal sampled states. With `--card-mode paired`, it also uses the mean action estimate across both horizons. The per-alternative adjustment is bounded by 0.016 and 40% of the sampled difference. A tie stays tied. Terminal scores remain exact and each override still requires independent samples. Use `--card-mode leaf` to measure the position contribution alone. Omit `--transformer` to run the ordinary search.

For a full data batch, generate the reference trajectories first. Each new batch adds 3,168 independent teacher deals on the same training lists. The commands assume the prepared archive, native builds and run folder described below. Use `--device cpu` on systems without an accessible GPU.

```sh
python3 -B "$src/jepa_boundaries.py" "$run" --repeats 4
python3 -B "$src/jepa_deltas.py" "$run" --batch 0 --workers 4
python3 -B "$src/jepa_card_data.py" "$run" --batch 0
python3 -B "$src/jepa_card_train.py" "$run" "$run/small-control" --device mps --size small --weight 0
python3 -B "$src/jepa_card_train.py" "$run" "$run/small-jepa" --device mps --size small
python3 -B "$src/jepa_card_train.py" "$run" "$run/small-full" --device mps --size small --full
python3 -B "$src/jepa_match.py" "$run" "$run/small-dev" --watch --segments --condition --memo --profile resources --value both --budget 64 --first 1 --margin .029 --transformer small-full
JEPA_TRAIN_PAIRS="$run/card-games-0" python3 -B -m unittest test_jepa_transformer
```

### Adding the first medium transformer to search

The 5,259,604-parameter transformer trained on 384,159 examples in one pass. The v48 comparison used 48 development deals from both seats. Both players used the same resources search against v115. The transformer contributed a position score and an action adjustment. The control used the original evaluators alone.

| Player | Wins | Losses | Engine errors | Win rate |
| --- | ---: | ---: | ---: | ---: |
| Control | 67 | 28 | 1 | 69.79% |
| With transformer | 60 | 34 | 2 | 62.50% |

The policies played different moves in 62 games. The transformer gained one win and gave up eight. One of the eight ended in an engine error. Counting all errors as non-wins, the difference was −7.29 percentage points, with a paired 95% interval of −12.50 to −3.13 points from resampling whole deals. This comparison measures the effect of adding the trained transformer to search. It leaves the contribution of the JEPA loss unresolved. The larger training run below has a matched control for that question.

At the first disagreement, only the control overrode v115 in 33 games, only the transformer overrode v115 in 24, and both chose different alternatives in five. The first group contained seven lost wins and the one gain. Among those seven losses, both policies examined the same initial menu and started with the same sampled draw in six games. In one game only the control searched the decision. Its choice was to activate Wasteland instead of passing. The second group contained the remaining loss. In that game the transformer cast Hawkeye's Bow and the control cast Wrenn's Resolve.

All of these counts refer to outcomes after the policies played the rest of each game. The diagnostic in `medium-prefix` keeps both lines through their first disagreement, then assigns v115 to both seats. It includes only the nine games in which outright win credit changed. These deliberately selected replays cannot estimate a policy's win rate.

The original executable reproduced all 18 full-game results from those nine comparisons, including the mana error. In seven cases the two shortened lines led to the same winner. In deal 35, seat 1, passing won while casting Force of Will lost when v115 resumed play. In deal 44, seat 0, both shortened lines failed on a stale mana ability. A first disagreement is weak evidence of which decision caused a full-game loss.

### Matched training on over a million positions

The [comparison schedule](jepa_scale.py) uses 38 uniform counterfactual shards from batch zero and 25 teacher-only shards from batch one. They cover 1,860 successful deals with 1,148,456 training examples, 1,138,331 distinct observations and 6,603 paired decisions. Of the paired decisions, 222 turn a non-win into a win for the acting player and 296 turn a win into a non-win. The active and loser-biased acquisition pilots supply no training data here.

Train two 5,259,604-parameter models in sequence with the same seed, observations, batch order, outcome supervision and action losses. The difference is the weight of the latent objectives and their variance penalty. Freeze the comparison schedule before evaluating either model. It reserves the next 11 unopened training shards, covering 88 matchups and 352 scheduled deals. The split checks both seat orders and seed overlap. Decklists can recur. These matchups are separate from campaign validation and confirmation.

The primary measurement is the difference in mean squared error on the predicted change to the acting player's outcome, JEPA minus control. A negative difference favors JEPA. Predict both actions at both horizons and average the probabilities for each action before subtracting. Secondary measurements include how many rescues and harms were ranked correctly, the net outcome changes selected at a margin of 0.032 and errors for paired positions after one and three turn boundaries. The 95% intervals resample entire matchups 10,000 times. The selected changes can come from the same game. They do not provide a game win rate.

```sh
python3 -B "$src/jepa_bulk.py" "$run" --batch 1 --limit 25 --workers 1
python3 -B "$src/jepa_yield.py" "$run" "$run/yield-38-25.json" --limit 38 --bulk 1 --bulk-limit 25
for loss in 1 0; do
  python3 -B "$src/jepa_card_train.py" "$run" "$run/cards-medium-38x25-w$loss" --size medium --device mps --full --epochs 1 --n 128 --limit 38 --bulk 1 --bulk-limit 25 --weight "$loss"
done
# Register once the first model settings exist. Score after both models and the reserved shards are complete.
python3 -B "$src/jepa_scale.py" "$run" "$run/scale-38x25" --register
python3 -B "$src/jepa_scale.py" "$run" "$run/scale-38x25"
PYTHONPATH="$run/scale-audit-code:$PYTHONPATH" python3 -B -m unittest test_jepa_scale_audit
python3 -B "$run/scale-audit-code/jepa_scale_audit.py" "$run"
```

Both checkpoints completed 9,261 steps and 1,184,579 example presentations each. Those counts include repeated observations. Of the 88 reserved matchups and 352 scheduled deals, 86 matchups and 323 deals contributed at least one alternative. The [independent audit](jepa_scale_audit.py) checked the checkpoint and prediction hashes and reproduced all three comparisons from the exported predictions.

| What the model sees | Pairs | JEPA MSE | Control MSE | JEPA minus control, paired 95% interval | Net rescues JEPA | Net rescues control |
| --- | ---: | ---: | ---: | --- | ---: | ---: |
| Action before simulation | 1,910 | 0.08503 | 0.08648 | −0.00145 [−0.01016, +0.00654] | −1 | −6 |
| Positions after one turn | 1,778 | 0.09996 | 0.09257 | +0.00739 [−0.00171, +0.01690] | −1 | +15 |
| Positions after three turns | 1,520 | 0.10046 | 0.09482 | +0.00564 [−0.00838, +0.01733] | +12 | +12 |

The primary comparison found no clear reduction in action error. At the fixed threshold JEPA recommended 288 alternatives, rescuing 18 losses and giving up 19 wins. The control recommended 322, rescuing 13 and giving up 19. The policies disagreed 374 times. JEPA helped on 24, hurt on 19 and broke even on 331. The gain of 0.26 net rescues per 100 alternatives has a paired 95% interval from −0.51 to +1.07.

For positions after one turn, JEPA lost 0.90 net rescues per 100 alternatives relative to control, with a paired 95% interval from −1.49 to −0.34. After three turns the net difference was zero. These secondary comparisons share deals and have no adjustment for multiple testing. The results give no reason to replace the browser opponent with either transformer. Full games test how search uses the predictions.

#### Full games with the matched transformers

The [paired game test](jepa_scale_duels.py) freezes the development schedule, search code, actor, v115 executable and training plan before either model finishes. It uses only the two specified checkpoints after verifying their hashes, training configurations and equal training volumes. Both models score simulated positions and provide an action prior in the same segmented resources search. Each faces v115 on all 48 development deals from both seats. Neither player's selection depends on the held-out prediction results.

The primary comparison subtracts the control's outright win rate from JEPA's. The report counts games gained and lost and estimates uncertainty by resampling whole deals. The original executable replays every completed game. Errors and draws count as non-wins. This development panel uses training decklists. Confirmation requires separate fresh pairings.

The preliminary full-game scores are 55 wins with JEPA and 58 without it in 96 development games each. Moves differed in 75 games. JEPA gained seven wins and lost ten, a difference of −3.13 percentage points with a paired 95% interval of −11.46 to +5.21. The same Pioneer seat failed in each arm and counted as a nonwin. The control passed 95 native replays. The JEPA audit is pending. This comparison concerns the 5.26M-parameter player, separate from the smaller Guide Long comparison.

Run from the archived v55 source snapshot with the same Python environment as the trainer.

```sh
python3 -B "$run/v55/jepa_scale_duels.py" "$run" --register
JEPA_DUELS_RUN="$run" PYTHONPATH="$run/v55:$PYTHONPATH" python3 -B -m unittest test_jepa_scale_duels
# After both checkpoints have been written
python3 -B "$run/v55/jepa_scale_duels.py" "$run"
```

#### Can the two Medium models improve the search when they agree?

The [first disagreement rule](jepa_first_choice.py) begins with resources and the two Medium players. At the first prompt where the moves differ, it switches to the JEPA search only when resources would follow v115 and both Medium players propose the same alternative. Otherwise resources continues. Only the chosen player acts afterward. The rule sees the current move proposals and v115’s choice. It cannot examine later actions or endpoints. The recorded choices were saved before joining game outcomes. The panel and overall model scores were already known, so this is exploratory.

| Rule | Switched games | Gains | Losses | Wins in 96 |
| --- | ---: | ---: | ---: | ---: |
| Resources with resolution checkpoints | 0 | 0 | 0 | 67 |
| Both models agree, continue with JEPA | 7 | 0 | 0 | 67 |
| Both models agree, continue with control | 7 | 0 | 0 | 67 |
| Add proposals from JEPA alone | 35 | 1 | 4 | 64 |
| Add proposals from control alone | 33 | 1 | 4 | 64 |
| Allow a majority to overrule resources | 21 | 0 | 5 | 62 |

The [six-player comparison](jepa_search_vote.py) consults resources, outlook, follow, tempo, initiative and route in that order. Only a player that has chosen the actual move at every preceding prompt may still vote. If the leading active player would keep v115, two families can agree to replace the move. Resources and outlook count as one family. This rule changed 17 games and won 66. It recovered no losses and gave up one win. Simple plurality changed one game without affecting its result. Accepting even a single proposal changed 64 games, recovering four losses and giving up seven wins.

The [risk comparison](jepa_search_risk.py) asks whether the player appears to be behind at the time of the proposal. The leading player keeps its own changes. An additional move needs at least two distinct sampled worlds, an improvement in every scored world and a v115 score below 0.5 in each. The rule recovered two wins and gave up three across 25 changed games. The difference against resources was −1.04 percentage points [−4.17, +2.08]. This comparison reused the same development results and tested several cutoffs. No variant qualified for confirmation.

The [independent recount](jepa_search_vote_audit.py) steps through the source players' recorded decisions in order. It matched the selected trajectories, scores and paired intervals for all 14 routing rules. In the primary six-player comparison, native replay verified all 16 changed games that reached an outcome. The seventeenth change occurred on the Pioneer seat with the same mana-payment error as resources. Both errors counted as nonwins. The secondary comparisons use the saved trajectories.

```sh
export PYTHONPATH="$run/v138:$run/v137:$run/v136:$run/v88:$PYTHONPATH"
python3 -B -m unittest test_jepa_search_risk test_jepa_search_vote test_jepa_first_choice
python3 -B "$run/v136/jepa_first_choice.py" "$run"
python3 -Bu "$run/v137/jepa_search_vote.py" "$run" --verify
python3 -B "$run/v138/jepa_search_risk.py" "$run"
```

### Separating changes of winner from their direction

The [second training stage](jepa_pivotal_train.py) starts from each 5,259,604-parameter Medium checkpoint. The [new head](jepa_pivotal.py) compares the two actions and their predicted future representations. It estimates how likely a change of winner is, then which side benefits given a change. The resulting distribution assigns probability to harm, no change and rescue. The predicted improvement is rescue probability minus harm probability. Reversing the order of actions exchanges harm and rescue. Identical actions have exactly zero effect.

Both models have 5,317,685 trainable parameters. Their new heads start with identical weights. They see the same minibatches in the same order, including the sampled horizon for each action. The earlier JEPA model keeps the latent prediction objective. The earlier supervised model continues without it. The pair losses compensate for the additional repetitions of decisions that changed the winner. Neither loss receives unpaired teacher decisions as negative examples.

The [training plan](jepa_pivotal_data.py) includes 4,800 scheduled deals across 304 training matchups, counting both the original checkpoints and 37 new training windows. Each window adds one counterfactual shard and one or two teacher-only shards. Neither order of any prediction matchup enters fitting. The [initial inventory](jepa_pivotal_inventory.py) checked 110 of 150 planned shards. These contained 1,912,906 examples from 3,224 successful deals, with 1,896,027 distinct observations, 10,952 paired alternatives, 343 rescues and 454 harms. These totals include the original checkpoints' 1,148,456 examples. They describe available data. Only completed updates establish how many examples trained the model.

After 31 of the 37 new windows, both runs had made 8,454 updates since resuming. The checkpoints had matching batch histories and finite weights. Recounting the 136 input shards consumed through this point, including the initial training, gave 2,199,603 examples from 3,985 deals and 2,180,960 distinct observations. Of 11,980 paired interventions, 378 rescued losses and 512 gave up wins. Repeated presentations do not increase those counts.

The [prediction test](jepa_pivotal_check.py) uses 352 new deals in shards 88 through 98 after both final checkpoints are locked. Of 88 matchups, 84 appeared in the earlier prediction comparison in the other seat order. This is a training experiment. The [inventory](jepa_pivotal_inventory.py) compared actual card quantities across mainboards and found zero shared lists between the 72 training lists and 118 validation and confirmation lists. It also checked that no training seed or prediction seed appeared on those schedules.

The primary measurement is paired mean squared error on the estimated outcome change, JEPA minus supervised. The bootstrap samples 88 whole matchups with replacement 10,000 times. The secondary checks compare each new head to the model's original action estimates and its starting checkpoint. The head sees the mover's current observation and legal options. It predicts future representations internally. Neither observed outcomes nor the actual future cards are inputs.

```sh
export PYTHONPATH="$run/v91:$PYTHONPATH"
JEPA_PIVOTAL="$run" JEPA_TRAIN_PAIRS="$run/card-games-0" python3 -B -m unittest test_jepa_pivotal test_jepa_transformer
python3 -B "$run/v91/jepa_pivotal_train.py" "$run" --register-only
python3 -B "$run/v91/jepa_pivotal_train.py" "$run" --device mps --smoke
python3 -B "$run/v91/jepa_pivotal_train.py" "$run" --device mps --follow
python3 -B "$run/v91/jepa_pivotal_inventory.py" "$run" inventory-complete.json
python3 -B "$run/v91/jepa_pivotal_check.py" "$run" --follow
```

### A second opinion on moves the resource player declined

The first Medium model gave up seven net wins on the 96 development games when it could change the whole search. The [new policy](jepa_reconsider.py) keeps every action the segmented resource player accepts. It can reconsider a choice only if that player kept v115's move and two successful simulations both scored an alternative strictly higher. At least one gain must exceed 0.016. No new simulation is required to reconsider the choice.

The search-only variant takes the eligible alternative with the highest mean gain. The two neural variants compare each alternative with v115 using the acting seat's visible menu. They take the largest positive predicted advantage, breaking ties in favor of the higher search rank. With the new head, advantage is the estimated probability of rescuing a loss minus the probability of giving up a win. On the earlier checkpoints only the original action values are available.

The [single-decision replay](jepa_reconsider_panel.py) covers 148 alternatives at 121 declined decisions in 54 of the 96 development games. Of these decisions, 51 had only the original forecast, 37 also had an extended forecast, 29 had an additional review and four had a reply check. Replay preserves all earlier interventions. It then tries one move and lets v115 play both seats to the end. The votes for each model pair are written before scoring their effects. An unresolved comparison has zero net credit and is counted separately. The resulting counts measure individual decisions. They may include several chances to rescue the same game.

The [full-game comparison](jepa_reconsider_duels.py) measures the effect of continuing to search after a changed move. All four policies play against v115 on the same 48 development deals in both seats. The primary contrast subtracts the supervised model's outright win rate from JEPA's. The original resource player and search-only variant provide secondary comparisons. Both analyses resample all 48 deals, keeping both seats and all decisions together. These are development comparisons. The next confirmation schedule remains separate.

The original v115 executable replays each distinct game. Each search request must match the recorded sequence of moves, observations and request arguments. At every point where the new policy could intervene, the replay retains the acting seat's view and both sampled advantages. Reuse requires every proposed choice to match the verified trajectory, including decisions to keep v115's move. A different move requires a new game. Both final checkpoints and matched training histories must be frozen before the full-game comparison uses the neural players.

The initial v94 runner stopped at the first proof write because it lacked the JSON import. The v95 correction adds the import and a save, resume and corruption test. The schedule, policies and comparison are identical. The original registration is retained in `reconsider-duels-v94`.

```sh
JEPA_PIVOTAL="$run" PYTHONPATH="$run/v95:$PYTHONPATH" python3 -B -m unittest test_jepa_reconsider_duels test_jepa_reconsider test_jepa_missed test_jepa_pivotal
python3 -B "$run/v93/jepa_reconsider_panel.py" "$run" --register-only
python3 -B "$run/v95/jepa_reconsider_duels.py" "$run" --register-only
python3 -Bu "$run/v93/jepa_reconsider_panel.py" "$run" --follow
python3 -Bu "$run/v95/jepa_reconsider_duels.py" "$run" --follow
```

### Limiting work inside a simulated decision

The existing 160-prompt limit cannot interrupt a payment search that recurses inside a single prompt. In four short stack samples of ongoing forecasts, two workers spent 205 of 206 and 186 of 188 observations at least four calls deep in the mana planner. Both reached depth six. The other two reached depths four and one. These samples diagnose particular slow runs. They cannot estimate how often this happens in ordinary play.

The [isolated actor build](jepa_work_build.py) layers a [counter](forecast_work.rs) over the archived engine and resolution checkpoints. Each attempted mana activation consumes one unit, including nested and failed attempts. Only independent forecasts can request this meter. It rejects requests to limit live play, replay checkpoints and paused paths. A forecast that crosses its limit returns no score for any move. This bounds the number of staged mana activations, with no guarantee about total runtime or other work.

The [decision wrapper](jepa_work.py) shares the remaining budget across all alternatives, hidden draws and follow-up checks at one prompt. If a later draw exceeds the limit it drops earlier scores, clears pending continuations and plays v115 through the rest of the turn. A missing hidden sample is accounted for separately. The original executables, the browser and both confirmation schedules are unchanged.

The [native check](jepa_work_check.py) reproduced 173 prompts and twelve forecasts on development deals 46 and 0. The new executable matched the original with the meter off, with 65,536 units and with exactly the measured allowance. Ten forecasts used no staged activations. Two forecasts at the first prompt of deal 0 used one each. A zero allowance discarded each of these two forecasts. Repeating the original request at the same live root reproduced its full response.

The first [full-game check](jepa_work_smoke.py) used development deal 46 in seat zero. The archived segmented resource player used an earlier hidden-card sampler. Its trials differed at prompts 3, 4 and 29, so v96 stopped at the comparison even though all the moves matched. The v99 check keeps the same deal, limits, pilot and first recorded run. It compares every forecast to an unmetered run with the same sampler from `actor-extend`. It also compares all actions, menus, observations and outcomes to the older segmented run and records the three trial differences separately.

With 65,536 units available per decision, all 16 searches matched the unmetered player. The game used 26 forecast calls, peaked at 21 staged activations in one decision and changed one move in 38 prompts. A zero allowance forced four fallbacks at prompts 0, 6, 17 and 33. The third exhausted its allowance on the fourth call. All four discarded their partial evidence and kept v115's move. The zero-budget game made no changes over 48 prompts. The original actor independently replayed all three runs. This test covers correctness on one development deal. It does not estimate playing strength or speed.

Run from the archived training directory with the pinned release dependencies, Cantrip encoder, v39 checkpoints and archived duel sources in place. Use a separate build directory inside the campaign folder. The v96 build stopped when the card-text library still referenced the original engine. The v97 builder rebuilt that dependency and set the compiler's Cargo version. The v98 builder also exposes the isolated libraries on the compiler's dependency search path, so the player and its dependencies resolve the same engine. The forecast counter and replay fixtures are unchanged.

```sh
rustc --edition=2024 --test "$run/v96/forecast_work.rs" -o "$run/test-forecast-work"
"$run/test-forecast-work"
PYTHONPATH="$run/v96:$PYTHONPATH" python3 -B -m unittest test_jepa_work
python3 -Bu "$run/v98/jepa_work_build.py" "$REPO" "$run" engine
python3 -Bu "$run/v98/jepa_work_build.py" "$REPO" "$run" actor
python3 -Bu "$run/v96/jepa_work_check.py" "$run" reference
python3 -Bu "$run/v96/jepa_work_check.py" "$run" pilot
python3 -Bu "$run/v99/jepa_work_smoke.py" "$run"
```

### Comparing two positions after a decision

[Collect paired views](jepa_leaf_pairs.py) from single-action training forks, then [fit a correction](jepa_contrast.py) to the Guide Long position estimate. A pair consists of the two positions seen by the player who made the choice, one or three turn boundaries later. Both continuations must finish successfully and both views must exist at the requested time. Identical views are retained. The model never receives a game result, deal identifier, or opponent's private view as input.

The regression uses differences between the frozen evaluators' scores and embeddings. A repeated view gives zero advantage. Swapping views negates the prediction. The correction is capped at 0.18 and bounded so both orientations stay in the probability range. A terminal branch keeps its actual result. When the reference branch has ended, the other branches use unmodified Guide Long values.

The first experiment used the 5.26M-parameter model trained on the first eight training shards. Shards 8–23 supplied the fit and 24–33 supplied the check. Both sides of a matchup are grouped together, including all its deals, decisions and horizons. Decklists can appear in multiple matchups. Four-fold cross-validation on the fitting matchups selects the penalty. The control omits all transformer features. Uncertainty is estimated by resampling whole check matchups.

The fit covered 4,819 pairs on 481 deals. On 2,891 pairs from 286 other deals, the corrected estimate reduced mean squared error from 0.09609 to 0.09531. The paired 95% interval for the difference was −0.00284 to +0.00127. The corrected estimate ranked 198 of 295 outcome-changing observations correctly, compared with 202 for Guide Long. A decision can appear at both horizons. The control without transformer features ranked 199 correctly. These results did not justify a new playing-strength benchmark.

```sh
python3 -B "$src/jepa_leaf_pairs.py" "$run" "$run/leaf-pairs-34" --model cards-medium-8 --start 8 --limit 34
python3 -B "$src/jepa_contrast.py" "$run" "$run/leaf-pairs-34" "$run/contrast-34" --split 24
JEPA_LEAF_RUN="$run" python3 -B -m unittest test_jepa_contrast
```

To use the fitted comparison in development, supply `--contrast contrast-34 --value mix --transformer cards-medium-8 --card-mode leaf --watch --condition --segments --profile guide` to the match runner. The archived experiment uses the v49 sources and checksums.

### Learning from the whole continuation

[The trajectory extractor](jepa_siblings.py) uses the same first 38 training shards as the move comparisons. Each recorded intervention changes one decision before v115 resumes play. The baseline and several alternate games can therefore reach the same turn with different boards. The extractor groups turn boundaries by starting deal, observing seat and absolute turn. It pairs different positions within each group. Pairs can include two different alternatives to the original game. These comparisons supply dense training examples. Several observations share the same eventual winner, so the number of pairs overstates the amount of independent evidence.

[The model](jepa_joint_outcomes.py) reads the acting seat's resources, combat features, hand and public card roles. It starts with Guide Long's frozen estimates. A shared neural network estimates the probabilities that neither continuation wins, only the first wins, only the second wins, or both win. The probability of a win only on the second line minus the probability of a win only on the first gives the estimated gain. Swapping the lines reverses that gain. Identical inputs give zero gain. The JEPA version also predicts how the difference between the two position embeddings evolves one or three turns later. The target encoder follows the online encoder by a moving average, and missing future observations supply no latent targets.

[The registered experiment](jepa_joint_fit.py) reserves shards 24–37 for the check. No unordered matchup or deal crosses that split. Each of two seeds fits both versions on the first 24 shards for ten epochs. Each deal contributes up to 160 pairs per epoch. Both versions use the same initialization and batch order, with the future prediction loss enabled only in the JEPA version. The primary measurement subtracts the supervised model's mean squared error from JEPA's on the original alternative versus v115, averaging the two forecast horizons for each complete decision. A negative difference favors JEPA. Secondary results count rescues and lost wins at a margin of 0.032. Intervals use 5,000 resamples of whole matchups.

The check matchups were also used in earlier exploratory comparisons. This test does not use the larger transformer's reserved prediction panel or the validation and confirmation games. The [independent score check](jepa_joint_audit.py) rebuilds forecasts in reverse order and compares labels and Guide Long scores with the earlier two-seat archive.

The 24 fitting shards yielded 97,021 different-position pairs, 16,446 with different outcomes. The check uses 1,856 original interventions with both horizons available on 404 deals across 110 other matchups. The audit reproduced all 4,076 available forecasts, including those without a third boundary. The maximum absolute error after swapping the lines was below 0.000001.

| Estimator | Mean squared error | Correctly ranked changes out of 188 | Moves recommended | Rescues | Wins lost | Net |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Guide Long | 0.09247 | 136 | 238 | 38 | 10 | +28 |
| Joint supervised | 0.09322 | 141 | 219 | 37 | 11 | +26 |
| Joint JEPA | 0.09439 | 137 | 202 | 28 | 10 | +18 |

JEPA minus supervised gave an error difference of +0.00117 with a 95% interval of −0.00135 to +0.00377. The net difference was −8 choices with an interval of −17 to +1. At the fixed decision margin, JEPA missed ten rescues relative to Guide Long while giving up the same number of wins. These results do not justify replacing Guide Long. The comparison tests a small paired network on visible aggregate features. The full transformer experiment has a separate training schedule and comparison.

```sh
python3 -B "$src/jepa_siblings.py" "$run" "$run/siblings-38"
SIBLING_ROOT="$run" python3 -B -m unittest test_jepa_joint
python3 -B "$src/jepa_joint_fit.py" "$run" "$run/siblings-38" "$run/joint-38" --register
python3 -B "$src/jepa_joint_fit.py" "$run" "$run/siblings-38" "$run/joint-38"
python3 -B "$src/jepa_joint_audit.py" "$run"
```

### Predicting reversals from both seats

The [reversal evaluator](jepa_reversal.py) asks two questions about a change to v115's move. A logistic regression estimates how often the move changes the winner. A second one estimates which line wins when the result changes. It learns direction only from decisive reversals. Multiplying the first probability by the signed preference from the second gives an expected change in win probability. Identical forecasts give zero gain. Swapping the lines reverses the sign and preserves the magnitude. Terminal outcomes stay exact.

[Extraction](jepa_views.py) reads both seats from the same training branch at one and three turn boundaries. Two branches with identical visible cards can have different opposing hands. The extractor preserves that distinction. Inputs include the position and race scores from both perspectives and the joint scores from four antisymmetric networks. These networks used a separate set of v115 games. The recurrent networks are excluded because their final training run included the reference trajectories. In play, only a simulated game after resampling supplies the other seat's observation.

Training shards 0–23 fit the two regressions. Shards 24–37 check them on other unordered matchups. This is a development comparison within the training archive. It shares some check matchups with the earlier position comparison. The separate transformer comparison retains shards 38–48. Results at each horizon count a recommendation when the predicted gain reaches 0.032 on one realized pair. The interval for extra rescues minus additional losses resamples whole matchups. Full games require independent sampled worlds and a real decision from the search policy.

```sh
python3 -B "$src/jepa_views.py" "$run" --limit 38
python3 -B "$src/jepa_reversal.py" "$run" "$run/reversal-38" --limit 38 --split 24
JEPA_REVERSAL_RUN="$run" python3 -B -m unittest test_jepa_reversal
```

With segmented conditioned search, `--value reversal` and `--value views-guide` use the same native actor, perspectives, and sampling protocol. The control applies the original 65% position and 35% race blend to the acting seat. Run both with the same profile and search budget. The source snapshot is v51.

The first fit used 7,139 observations from 713 training deals. Of the 2,220 other decisions with both futures available one turn later, 80 could rescue a loss and 120 could give up a win. The learned model reduced mean squared error from 0.08890 to 0.08704. Its recommendations rescued 23 losses and surrendered nine wins, for a net of 14. Guide Long rescued 30 and lost 13, for a net of 17. Three turns out, both had a net of 24 on 1,856 paired observations. The shorter and longer comparisons overlap.

The simpler joint evaluator rescued 41 and lost 13 at one turn. Its extra 11 net rescues had a paired 95% interval of 0 to 23 over matchups. At three turns the difference was four with an interval of −6 to 15. This exploratory comparison motivated a full development run with the same two-seat simulator and resources search for both players. Each faces v115 separately. The control uses Guide Long's weights with this run's search budget. The v52 sources add `views-opposed` for this comparison.

Both fixed evaluators can also be checked on the earlier 24 shards because they were trained on separate trajectories. There the one-turn difference reversed to −6. Across all 6,107 one-turn pairs the joint evaluator had a net of 43, compared with 38 for the Guide blend. The paired 95% interval on the difference ran from −12 to +23. Across 5,108 three-turn pairs the difference was +4 with an interval of −13 to +21. These comparisons remain inconclusive.

```sh
for arm in views-opposed views-guide; do
  python3 -B "$src/jepa_match.py" "$run" "$run/$arm-dev" --watch --segments --condition --memo --profile resources --value "$arm" --budget 64 --first 1 --margin .032 --workers 1
done
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/views-guide-dev" --verify-all
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/views-opposed-dev" --verify-all --versus "$run/views-guide-dev"
```

On the complete development schedule, `views-opposed` won 51 of 96 games with two engine errors. The matched `views-guide` control won 63 of 96 with one error. The native actor replayed all 94 and 95 completed games, respectively. The two searches differed in 73 games. Switching to the joint evaluator gained three wins and lost 15, a difference of −12.5 percentage points (paired 95% interval −19.8 to −6.25). The earlier one-turn improvement did not transfer to repeated play. We kept the original position and race blend.

### Checking a longer forecast before pruning a move

The [paired forecast report](jepa_temporal_report.py) matches the same move, deal, turn and seat on uniform training shards 0–37. Of 6,107 decisions with a forecast at the next turn boundary, 5,108 had forecasts for both moves two turns later as well. Those pairs cover 1,117 deals and 298 unordered deck matchups. The comparison excludes earlier finishes. It counts a rescue when the recommended move turned a loss into a win on the original training deal and a harm when it lost a win. A deal can contribute several decisions. The counts below measure opportunities on these recorded continuations. They cannot estimate a full-game win rate.

| Evaluator and margin | Next boundary, rescues / harms | Third boundary | Average | Net gain over next, 95% interval | Net gain over third, 95% interval |
| --- | ---: | ---: | ---: | ---: | ---: |
| Guide, 0.032 | 70 / 36 | 96 / 47 | 95 / 33 | +28 [12, 45] | +13 [0, 27] |
| Position, 0.029 | 68 / 37 | 93 / 42 | 90 / 31 | +28 [11, 45] | +8 [−3, 20] |

Each of 5,000 bootstrap replicates resamples whole matchups, keeping all their decisions and both forecasts together. The advantage over the short forecast appeared in both the first 24 and remaining 14 shards. The benefit over simply looking farther is uncertain.

The [v54 player](jepa_temporal.py) applies the position comparison during the first screen in segmented resources search. Each alternative uses the same conditioned sample at both boundaries. The two values count as one observation. If the first forecast ties exactly, ends a branch or cannot be extended, its score stands. A later terminal outcome makes the whole comparison use the later scores. Decisions already using deeper search retain their original policy. The control `temporal-far` performs the same searches and uses the later value alone whenever available. Both play v115 on the same 48 development deals from both seats. The historical control uses the same sampler and position weights. Independent confirmation remains separate.

```sh
python3 -B "$src/jepa_temporal_report.py" "$run" "$run/temporal-38"
for arm in temporal temporal-far; do
  python3 -B "$src/jepa_match.py" "$run" "$run/$arm-dev" --watch --segments --condition --memo --profile resources --value "$arm" --budget 64 --first 1 --margin .029 --workers 1
done
JEPA_TEMPORAL_RUN="$run/temporal-dev" python3 -B -m unittest test_jepa_temporal
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/temporal-dev" --verify-all --versus "$run/resources-segments"
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/temporal-far-dev" --verify-all --versus "$run/resources-segments" "$run/temporal-dev"
```

The combined forecast won 64 of 96 development games. Native replay verified 95 completed games and the engine error counted as a nonwin. Relative to the segmented resources player's 67 wins, the combined forecast recovered two losses and gave up five wins. The paired change was −3.13 percentage points with a 95% interval of −8.33 to +2.08.

### Evaluating a sequence of simulated turns

The [trajectory extractor](jepa_paths.py) follows both moves from each of 6,603 successful training interventions. Each branch supplies values at the next five turn boundaries. Every nonterminal boundary has three estimates from the same sampled game. These are the acting seat's Guide Long value, one minus the rival's Guide Long value, and the joint evaluator of both hands and boards. Only simulated games expose the rival's view. All estimates use the original acting seat's perspective.

A branch that ends before a boundary supplies its actual result there and at all later boundaries. A game ending during turn 7 still uses the observation at the start of turn 7. A missing earlier turn is an error. When either move has finished by the requested depth, the evaluator uses only the final boundary for both moves. This prevents a forecast from diluting a known result.

The [pooling model](jepa_path_value.py) uses one set of nonnegative weights summing to one across the forecasts. It applies the same weights to every candidate move. Static weights depend only on the turn and evaluator. Adaptive weights also use seven measures of agreement, including whether the estimates for the different moves diverge or reverse direction. Neither can change its answer when candidates are reordered. The [fit](jepa_path_fit.py) minimizes the squared error in the change of result from v115's action to its alternative. Four-fold cross-validation groups whole unordered matchups and selects the regularization strength using only the 4,215 decisions in shards 0–23.

The other 2,388 decisions on 406 deals from 110 matchups form the comparison. They include 80 potential rescues and 121 potential harms. These training shards were used in earlier exploratory checks. No validation, confirmation, or reserved transformer evaluation games enter this comparison. The two-point control averages the acting seat's Guide Long scores at the first and last requested boundaries. The margin is 0.032 throughout. Rescue and harm counts below describe changes to individual recorded decisions with v115 continuing on both sides.

| Forecast | Mean squared error | Rescues | Harms | Net |
| --- | ---: | ---: | ---: | ---: |
| First boundary only | 0.08327 | 30 | 13 | 17 |
| Guide at 1 and 3 | 0.07571 | 44 | 10 | 34 |
| Uniform weights through 3 | 0.07516 | 45 | 8 | 37 |
| Static weights through 3 | 0.07505 | 44 | 8 | 36 |
| Adaptive weights through 3 | 0.07508 | 43 | 8 | 35 |
| Guide at 1 and 5 | 0.06595 | 53 | 10 | 43 |
| Last Guide score at 5 | 0.06651 | 55 | 8 | 47 |
| Uniform weights through 5 | 0.06479 | 55 | 8 | 47 |
| Static weights through 5 | 0.06391 | 53 | 7 | 46 |
| Adaptive weights through 5 | 0.06427 | 53 | 6 | 47 |

The registered primary comparison at three boundaries was inconclusive. Adaptive weighting changed squared error by −0.00063 relative to Guide at 1 and 3, with a paired 95% interval of −0.00185 to +0.00045. At five boundaries the static fit had the lowest error. Its difference from Guide at 1 and 5 was −0.00204 [−0.00365, −0.00061]. Net rescues increased by three [−3, +10] at that depth. The data provide clearer evidence for longer forecasts than for fitting the weights.

The [exploratory depth comparison](jepa_path_depth.py) found 12 additional net rescues [1, 23] for static weights at five boundaries over Guide at 1 and 3. Of these, zero came from 532 decisions where one or both branches had already ended at three boundaries. Three came from the 347 decisions where a first finish occurred within the two extra turns. Nine [−2, 20] came from 1,509 decisions with both branches still running at five boundaries. The intervals use 5,000 paired bootstrap samples of unordered matchups. The finish groups were calculated after scoring and cannot guide a live decision.

The [audit](jepa_path_audit.py) checked all 11,215 paired forecasts available in the earlier archive, then read one group of four original training deals from each shard. It verified 6,775 live observations and 1,895 finished observations. Maximum absolute disagreement was below 0.0000002. Reversing the moves reproduced the opposite difference on all 2,388 comparison decisions.

The [native comparison](jepa_path_native.py) tests a single incremental rollout against separate simulations started from the same sampled position. Each move retains its cumulative budget of 160 callbacks for all five turns combined. If any move reaches the limit, only depths that succeeded for the entire menu are available. A first-turn failure discards the draw.

Across three sampled positions, all 35 forecasts matched the separate simulations exactly. These included 21 live positions and 14 terminal positions. All 14 tests passed with the three recorded comparisons available.

The [paired development runner](jepa_path_duels.py) compares static five-boundary weights with the two-point three-boundary control in full games against v115. The [players](jepa_path_player.py) use the same flexible candidate list and cap of 64 searches, with two usable samples required in four attempts. They fall back to a common shorter score on truncated paths. They can share sampled draws within a single game and seat up to the first differing action. The two-point policy cannot use the later predictions. The comparison checks all 48 development deals from both seats and replays completed games with the original actor. These games cannot count toward confirmation.

```sh
python3 -B "$src/jepa_paths.py" "$run" "$run/paths-38"
python3 -B "$src/jepa_path_fit.py" "$run" "$run/paths-38" "$run/path-fit-38" --register-only
python3 -B "$src/jepa_path_fit.py" "$run" "$run/paths-38" "$run/path-fit-38"
python3 -B "$src/jepa_path_audit.py" "$run"
python3 -B "$src/jepa_path_audit.py" "$run" --fit-only
python3 -B "$src/jepa_path_depth.py" "$run"
python3 -B "$src/jepa_path_native.py" "$run" "$run/paths-native"
JEPA_PATH_NATIVE="$run" python3 -B -m unittest test_jepa_paths test_jepa_path_player
python3 -B "$src/jepa_path_duels.py" "$run" "$run/path-duels"
```

### Spending the five-turn search budget

The [first-turn screen](jepa_path_screen.py) decides whether a menu merits four more simulated turns. At the first boundary, the acting seat, rival and joint forecasts each compare the teacher's choice with its alternatives. The tie rule ends the search and keeps v115 when every score difference is within 0.000001. A terminal result or any other difference keeps the full menu. A second draw always receives the full search.

The [study](jepa_screen_study.py) compares that rule with a learned screen. A logistic model predicts whether the five-turn score would reach the 0.016 threshold for requesting a second sample. It trains on three quarters of the matchups in shards 0–23. Every fourth sorted matchup from those shards sets its cutoff. The frozen five-turn scorer used all 24 fitting shards. The goal was to keep 95% of eligible pairs on shards 24–37. This is an exploratory check on reused training matchups. It includes actions outside the player's usual shortlist.

| Rule at the first boundary | Eligible pairs retained | Simulated turns saved | Rescues | Wins lost |
| --- | ---: | ---: | ---: | ---: |
| Always continue | 324/324 | 0% | 53 | 7 |
| Stop on ties | 309/324 | 25.0% | 52 | 7 |
| Learned cutoff | 298/324 | 33.3% | 52 | 6 |
| Require a 0.016 Guide advantage | 178/324 | 63.4% | 30 | 5 |

The learned rule kept 92.0% [88.7%, 94.9%]. The tie rule kept 95.4% [92.9%, 97.6%]. On the 1,228 actions actually on the resources shortlist, the tie rule retained only 165/178 eligible pairs (92.7%) and saved 19.2% of simulated turns. The [audit](jepa_screen_audit.py) reconstructed all 2,388 recorded alternatives, menus, termination flags and outcomes. Requiring byte-identical projections from both seats preserved all 53 rescues but saved only 9.0% of simulated turns across all alternatives.

The [budget comparison](jepa_screen_trade.py) uses the tie rule on ordinary choices and one turn of Guide scoring on up to three previously omitted options. It scores one realized continuation per pair at a margin of 0.032. Always looking five turns ahead on the original shortlist took 10,600 simulated turns and yielded 34 rescues and three lost wins. The expanded policy took 9,699 simulated turns and yielded 44 rescues and five lost wins. The net gain was eight [1, 16], with 8.5% [5.4%, 11.4%] fewer simulated turns. Intervals use 5,000 bootstrap samples of whole unordered matchups. The same deal can supply multiple rescues. The calculation charges one unit per active branch and turn. It cannot establish CPU savings or win rate.

The [native check](jepa_screen_native.py) compared interrupted forecasts with the earlier single-pass and separate simulations. All 35 forecasts agreed, including 14 finished positions. A pending sample expires on the next request. The native engine preserves the 160-callback limit separately for each option across the pause.

The [Wide player](jepa_wide.py) only tries the extra choices after the primary search keeps v115. It uses up to 64 primary menus and 12 additional menus per game, at most one extra menu per category and turn. Changing a move still requires two matched samples with mean advantage at least 0.032 and neither below −0.01. The [development runner](jepa_wide_duels.py) compares it with static-5 across 48 deals in both seats. It can reuse simulation records from that player only through an identical prefix in the same game and seat, matching the prompt, visible observation, requested options and sampling salt. The original v115 executable checks every searched menu and final result independently. The reported CPU time covers newly computed samples, so it cannot measure a speedup over the uncached player.

Run the study from v60 and the native comparison and full games from v61. The development runner follows the static-5 games as they become available.

```sh
python3 -B "$run/v60/jepa_screen_study.py" "$run" "$run/screen-38" --register-only
python3 -B "$run/v60/jepa_screen_study.py" "$run" "$run/screen-38"
python3 -B "$run/v60/jepa_screen_audit.py" "$run" "$run/screen-audit"
python3 -B "$run/v61/jepa_screen_trade.py" "$run"
python3 -B "$run/v61/jepa_screen_native.py" "$run" "$run/screen-native"
JEPA_PATH_NATIVE="$run" PYTHONPATH="$run/v61:$PYTHONPATH" python3 -B -m unittest test_jepa_wide test_jepa_paths test_jepa_path_screen test_jepa_path_player
python3 -B "$run/v61/jepa_wide_duels.py" "$run" "$run/wide-dev" --register-only
python3 -B "$run/v61/jepa_wide_duels.py" "$run" "$run/wide-dev" --follow
```

### Choosing between one, three and nine turns

The [extended training paths](jepa_long_paths.py) use the original 6,603 paired decisions on shards 0–37. Each position is a real training continuation, so it supplies only one realized draw of the hidden cards. The extractor cross-checks every score and terminal status at the first five turn boundaries against the earlier archive. It then reads four more boundaries, keeping a terminal result fixed thereafter. The work estimates count active turns per branch, including the turn that ends the game, and decision prompts recorded from the fork onward. These measures exclude host overhead and callbacks omitted by the collector.

The [controller](jepa_extension.py) starts with the same three evaluators as the five-turn policy. After one turn it stops on a tie across all three perspectives unless a branch has ended. After three it predicts whether the nine-turn estimate would change which side of the 0.032 margin an alternative falls on. A logistic regression sees the differences between moves, changes in those differences over time, disagreement across evaluators and whether either line has finished. Each extra option is compared to v115. If any needs more work, the whole menu continues together. An already finished pair does not trigger further search.

The [fit](jepa_extension_fit.py) separates unordered matchups in shards 0–23 into fitting and calibration subsets. The calibration subset consists of groups whose IDs are divisible by four. It sets one cutoff to allow as many extensions as possible within 95% of the five-turn player's total turn count and 95% of its recorded decision count. The primary comparison uses the original five-turn weights and checks the new policy on shards 24–37. The results cover 2,388 decisions from 406 deals and 110 matchups. No separate validation, confirmation or reserved transformer evaluation games enter this experiment.

| Search | Rescues | Wins lost | Net | Active turns | Recorded prompts | Mean squared error |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Three turns | 46 | 9 | 37 | 13,367 | 124,568 | 0.07447 |
| Five turns | 53 | 7 | 46 | 20,605 | 210,879 | 0.06391 |
| Nine turns | 71 | 6 | 65 | 31,247 | 349,569 | 0.04497 |
| Selective | 65 | 5 | 60 | 18,666 | 199,548 | 0.05570 |

The selective policy stopped at one turn on 717 decisions, three on 828 and nine on 843. It gained 14 net rescues relative to fixed five, with a paired 95% bootstrap interval of 6 to 23 over matchups. It used 9.4% fewer turns and 5.4% fewer recorded prompts. Deeper search can see outcomes that actually occur during the longer simulation. The recorded hands and draws here agree with the continuation that supplies the label. A deployed player must estimate the effect across hidden worlds.

The [prompt limit audit](jepa_extension_audit.py) approximates the engine's 160-callback limit by stopping both moves before either exceeds 160 recorded decisions. On that measure 117 selective and 11 five-turn comparisons are shortened. Net rescues become 59 and 46, respectively. The change of +13 [4, 23] includes +8 where neither branch had ended after nine turns. With the stricter proxy of 80 decisions the change falls to +4 [−4, 12]. Only the native actor measures the actual callback limit.

The [exploratory random comparison](jepa_extension_random.py) keeps the tie rule and extends a uniform subset of the 1,308 eligible decisions after turn three. Under the 160-prompt proxy, extending the same number in expectation yields 53.76 net rescues. Allowing the random policy the same expected work on the original uncapped paths yields 54.62. The latter difference of +4.38 [−0.62, 8.99] leaves uncertainty about the advantage of learned allocation over uniform extension. Both intervals hold the extension probability fixed.

The [live pilot](jepa_extension_player.py) calls the native actor at one and three turns, then requests the remainder on the same sample if warranted. Every branch retains one cumulative work counter. On a late failure it uses the last complete common forecast at three turns or earlier. The [native check](jepa_extension_native.py) interrupted three samples after one, three and five turns, then resumed them to nine. All 63 positions, including 30 terminal positions, matched the independent actor. The check also exercised invalid depths, changed simulation salts and attempts to resume a finished or discarded sample.

[Development play](jepa_extension_duels.py) pairs this policy with the frozen five-turn control on the same 48 deals from both seats. Both face v115, compare two conditioned samples in up to four attempts, and use the same threshold, minimum gain, candidate list and 64-search limit. Their sampled continuations are computed independently and compared until the players disagree. The original v115 actor checks the live menu and outcome for each completed game. The recorded-decision scores above do not determine a playing win rate.

```sh
python3 -B "$run/v63/jepa_long_paths.py" "$run"
python3 -B "$run/v63/jepa_extension_fit.py" "$run" --register-only
python3 -B "$run/v63/jepa_extension_fit.py" "$run"
python3 -B "$run/v63/jepa_extension_audit.py" "$run"
python3 -B "$run/v63/jepa_extension_random.py" "$run"
python3 -B "$run/v63/jepa_extension_native.py" "$run"
JEPA_EXTEND="$run" JEPA_PATH_NATIVE="$run" PYTHONPATH="$run/v63:$PYTHONPATH" python3 -B -m unittest test_jepa_extension_player test_jepa_extension test_jepa_path_player test_jepa_wide
python3 -B "$run/v63/jepa_extension_duels.py" "$run" --register-only
python3 -B "$run/v63/jepa_extension_duels.py" "$run"
```

### Which alternatives deserve a longer search?

The [menu reconstruction](jepa_breadth.py) aligns every intervention from the original training games with its nine-turn continuation. The initial shortlist contains up to four priority actions or six other choices. The second list adds up to three spells or abilities. The broader list preserves those slots, then fills up to the native limit of eleven alternatives in menu order on supported prompts. It excludes passing in place of a land drop. Candidate coverage is measured before duplicate suppression, sample availability and per-game limits.

On the 2,388 check pairs, the 160-prompt approximation gives the following decomposition. A net rescue is a proposed change that wins a previously lost game, less any change that loses a previously won game. The two methods see the same recorded alternative in each row.

| Alternative | Pairs | Possible rescues | Five-turn net | Selective net | Change |
| --- | ---: | ---: | ---: | ---: | ---: |
| Initial shortlist | 1,228 | 50 | 31 | 36 | +5 |
| Additional spells or abilities | 565 | 18 | 11 | 15 | +4 |
| Outside both lists | 595 | 12 | 4 | 8 | +4 |

The [one-turn screen](jepa_triage.py) uses score differences, agreement across the three estimators, and their confidence after the first simulated turn. Two classifiers predict whether deeper search will recommend a switch and whether it will recommend a switch that rescues a loss. Each divides its predicted probability by estimated additional work. The simpler rule uses the first Guide score difference. A terminal branch always qualifies. On completely tied, unfinished menus the player keeps v115. For a larger menu a single qualifying option would advance all options together.

The [comparison](jepa_triage_study.py) calibrates a cutoff separately for each rule on a quarter of the training matchups in shards 0–23. Every first-turn preview counts against both budgets. The calibration target is 95% of the work of searching the initial shortlist for five turns. All rules use the same frozen three-to-nine-turn controller after the screen. The random reference extends the same mandatory pairs and spends up to the same totals in expectation on optional pairs. The [audit](jepa_triage_audit.py) reconstructs the decisions, charges, and paired differences. The check split has already been studied. These are exploratory decisions on training decks, with one realized comparison per fork and no second draw.

Of 6,603 interventions, 6,588 fit the broader list. The seven exclusions on the check split contained no rescues. At a 160-prompt cap approximation the [independent calculation](jepa_triage_audit.py) gives the following comparison. Work counts the requested depth through game end and charges each pair independently.

| Method | Rescues | Lost wins | Net | Active turns | Encoded prompts |
| --- | ---: | ---: | ---: | ---: | ---: |
| Five on original list | 34 | 3 | 31 | 10,600 | 95,523 |
| Selective on original list | 39 | 3 | 36 | 10,420 | 96,191 |
| Broader list, rescue screen | 40 | 3 | 37 | 10,436 | 95,534 |
| Broader list, switch screen | 43 | 2 | 41 | 9,877 | 92,536 |
| Broader list, selective on every pair | 64 | 5 | 59 | 18,607 | 198,354 |

The primary rescue predictor exceeded the prompt budget by 11 and improved net rescues over selective search on the original shortlist by one [−13, +15]. The first-turn Guide rule scored 34 net. The secondary switch screen advanced 571 pairs and rescued games on 37 distinct deals. It gained five [−8, +18] against selective search on the original shortlist, ten [−3, +23] against five turns, and 19.36 [9.86, 29.59] against expected random allocation. Intervals use paired bootstrap samples of 110 unordered matchups. The switch rule met both work targets on this check. The advantage over existing shortlists remains uncertain.

The [live player](jepa_triage_player.py) applies the switch screen on the first successful draw. A rejection retains v115. A promising menu advances together to three or nine turns. A proposed change still requires the ordinary selective search on a second independent draw, including the usual margin and minimum. The [development experiment](jepa_triage_duels.py) measures outright wins against v115 in both seats on the same 48 deals as the original selective player. It checks each root menu and replays each completed game in the original actor. Neither this comparison nor the training checks contribute to confirmation.

```sh
python3 -B "$run/v65/jepa_breadth.py" "$run"
python3 -B "$run/v65/jepa_triage_study.py" "$run" --register-only
python3 -B "$run/v65/jepa_triage_study.py" "$run"
python3 -B "$run/v65/jepa_triage_audit.py" "$run"
JEPA_WINDOWS_RUN="$run" JEPA_EXTEND="$run" PYTHONPATH="$run/v65:$PYTHONPATH" python3 -B -m unittest test_jepa_triage test_jepa_extension test_jepa_extension_player test_jepa_windows
JEPA_EXTEND="$run" JEPA_PATH_NATIVE="$run" PYTHONPATH="$run/v66:$PYTHONPATH" python3 -B -m unittest test_jepa_triage_player test_jepa_triage test_jepa_extension_player test_jepa_extension test_jepa_path_player test_jepa_wide
python3 -B "$run/v66/jepa_triage_duels.py" "$run" --register-only
python3 -B "$run/v66/jepa_triage_duels.py" "$run"
```

### Can a single option justify a deeper search?

In v66 one move could tie v115 and have a high switch score while a different move had a low score but differed from v115. This combination admitted the entire menu. The [revised rule](jepa_triage.py) requires one alternative to meet both conditions. A terminal result still admits the entire menu. With one alternative the two rules agree.

The [paired development comparison](jepa_joint_screen.py) uses the 48 original deals in both seats. It checks each v66 game against its replay stamp, reconstructs the original votes and runs the new rule on the exact first checkpoint. If any chosen action changes or removing a trial might expose another menu on the same turn, the new player must play the game from the start and the original actor must replay it. Otherwise every action and observation matches the verified parent. Reused games supply counts of simulated turns and callbacks only. CPU time cannot be inferred from those counts.

On the deal that exposed the bug, the first seat still used 232 simulated turns and 3,103 callbacks. In the second seat, four menus stopped early. Turns fell from 236 to 101 and callbacks from 4,005 to 1,660. Both seats made the same moves as before. This example informed the correction and carries no independent evidence of strength.

```sh
JEPA_JOINT="$run" PYTHONPATH="$run/v69:$PYTHONPATH" python3 -B -m unittest test_jepa_joint_screen test_jepa_triage_player test_jepa_triage
python3 -B "$run/v69/jepa_joint_screen.py" "$run" --register-only
python3 -B "$run/v69/jepa_joint_screen.py" "$run" --follow
```

### Do the recommendations survive a second hidden draw?

The [panel](jepa_resample_panel.py) covers the same 2,388 training checks. An intervention that leaves the result unchanged contributes zero to net rescues regardless of the decision. The engine therefore needs to reconstruct only the 201 nonzero interventions across 123 deals. These include all 80 rescues and all 121 lost wins, independent of the screen's recommendation. No outcome labels enter play.

The [simulator](jepa_resample.py) returns to the v115 line after each decision. It offers v115 and the single recorded alternative to all methods. Both depth rules share draws, with checkpoints at one, three, five and nine turns. Separate votes enforce the original two-draw margin and floor. The [analysis](jepa_resample_report.py) compares the switch screen with the selective shortlist, preserving all 110 matchup groups in the paired bootstrap. It reports unavailable samples and incomplete votes separately. These conditional interventions cannot estimate full-game win rate or CPU cost per policy.

```sh
python3 -B "$run/v67/jepa_resample_panel.py" "$run"
python3 -B "$run/v67/jepa_resample_run.py" "$run" --register-only
python3 -B "$run/v67/jepa_resample_run.py" "$run"
python3 -B "$run/v67/jepa_resample_report.py" "$run"
```

The completed uniform study spent 1,376.17 combined CPU seconds on 123 training deals, plus 105.86 seconds for supplementary stopping checks. The simulation used new hands and new draw orders. The original continuations that supply the win labels match the recorded forecasts by construction. Resampling breaks that agreement. Five interventions yielded no valid draw, and two had an insufficient second sample for the selective policy before shortlist and screen exclusions. Of the 39 rejected samples, 26 changed the observation and 13 invalidated the prefix.

| Search | Net on original continuation | Rescues on fresh draws | Harms | Net on fresh draws | Distinct rescued deals |
| --- | ---: | ---: | ---: | ---: | ---: |
| Five turns, original list | 31 | 12 | 7 | 5 | 12 |
| Selective depth, original list | 36 | 8 | 7 | 1 | 8 |
| Five turns, broader list | 46 | 23 | 12 | 11 | 21 |
| Selective depth, broader list | 59 | 16 | 11 | 5 | 14 |
| Switch screen, broader list | 41 | 11 | 6 | 5 | 10 |

The switch screen lost 36 net rescues relative to the recorded continuations, with a paired 95% interval of [−49, −24]. Only 11 of the previous 43 rescues survived. The [one-draw comparison](jepa_draw_transfer.py) applied the same screen and a 0.032 threshold on the first fresh draw. It rescued 13 losses and gave up seven wins. Requiring two votes removed three rescues and one harm and added one new rescue, a net change of −1 [−5, 3]. The large drop was already present with the first fresh draw. This comparison cannot separate uncertainty in hands from uncertainty in future draws or errors in the evaluator.

The [stopping comparison](jepa_repeat_panel.py) scored 20 rescues on 18 deals and nine harms on seven deals using forecast-based stopping for both draws. The paired difference from the switch screen was +6 [0, 13]. Using selective depth for the second vote produced 16 rescues and nine harms. The simpler first-vote cutoff produced nine rescues and six harms. Wide five-turn search tied the best net result. The evidence does not establish a reliable gain from a more complex controller. None of these results change the confirmed win rate.

Run `PYTHONPATH="$run/v80:$PYTHONPATH" python3 -B "$run/transfer-code/jepa_draw_transfer.py" "$run"` after the uniform report to recompute the one-draw comparison.

### Does the order of two hidden draws change the vote?

The [development audit](jepa_order_audit.py) compared four recent players with the same segmented resources player. It counted both seats of every deal and treated the one engine error in each run as a non-win. Each row had 95 native replays of completed games. The historical segmented reference has a score audit. Its independent replay is being collected separately. The intervals resample all 48 deals in pairs.

| Development variant | Wins of 96 | Games with different moves | Gained | Lost | Difference in percentage points and 95% interval |
| --- | ---: | ---: | ---: | ---: | ---: |
| Additional windows | 67 | 49 | 3 | 3 | 0.0 [−4.2, +4.2] |
| Short and long forecasts | 64 | 47 | 2 | 5 | −3.1 [−8.3, +2.1] |
| Two-sided Guide | 63 | 44 | 1 | 5 | −4.2 [−9.4, 0.0] |
| Supervised Medium on the larger corpus | 58 | 73 | 3 | 12 | −9.4 [−16.7, −2.1] |

These are development comparisons with a 67-win reference. Comparing the supervised transformer with the corresponding JEPA player requires the separate matched test. None of these four won any of the 19 seats missed by all the earlier players in the [coverage study](jepa_frontier.py).

Of the reference's 2,981 probes, 2,389 kept the original choice after one successful initial forecast with no subsequent failed draw. Of these, 364 also had a longer review. In 1,198 unreviewed cases with attempts left, the best alternative cleared the −0.01 floor but missed half the local margin. They included 643 exact score ties. This occurred in 92 games, including all 19 unresolved seats. It counts possible extra work. It cannot tell us whether that work recovers a win.

The [five-turn comparison](jepa_symmetric.py) tests one alternative at a time on the original training panel. Previously the first valid draw needed an improvement of at least 0.016 to request another. The second could score as low as −0.01 provided the average was at least 0.032. Swapping the valid draws would reverse nine accepted decisions for history and eight for uniform. The new rule applies the −0.01 floor to either draw and keeps the 0.032 mean. A result below the floor can stop immediately. Both methods get four attempts and use the same sampler, seeds, opponents and evaluation weights.

The [replay](jepa_symmetric_panel.py) requires 81 further comparisons on 45 training deals, 38 for history and 43 for uniform. It reconstructs the v115 prefix and hand prior, repeats the original draw exactly and then requests the remaining evidence. One additional uniform decision already spent all four attempts. The [analysis](jepa_symmetric_report.py) recomputes score differences directly from the traces and freezes votes before joining outcomes. Its primary comparison is the change in net rescues for history. It includes all 2,388 interventions, including 2,187 ties, with paired bootstrap intervals over 110 matchup groups and separately over 406 deals. The old results were known when designing this comparison. This is a training diagnostic. Its prompt counts cover the selected outcome-changing interventions only.

```sh
export PYTHONPATH="$run/v97:$run/v90:$PYTHONPATH"
python3 -B -m unittest test_jepa_symmetric test_jepa_symmetric_report
python3 -B "$run/v97/jepa_order_audit.py" "$run"
python3 -B "$run/v97/jepa_symmetric_panel.py" "$run" --register-only
python3 -B "$run/v97/jepa_symmetric_report.py" "$run" --register-only
python3 -Bu "$run/v97/jepa_symmetric_panel.py" "$run"
python3 -Bu "$run/v97/jepa_symmetric_report.py" "$run"
```

The order-independent rule gained **four net rescues on four training deals** with the history sampler. Both the matchup and deal bootstrap gave 95% intervals of [+1, +8]. The rule recovered 34 losses and surrendered 11 wins, compared with 30 and 11 previously. The number of distinct deals with a rescue rose from 27 to 29. Four cases had no usable draw and one had insufficient evidence. The counted prompts increased from 25,779 to 29,447 (+14.2%).

With uniform sampling, the rule gained three rescues and lost two wins, for a net difference of +1 [−3, +5] over matchups. The number of distinct deals with a rescue increased from 21 to 23. Five cases had no usable draw and three had insufficient evidence. The counted prompts rose from 25,238 to 29,514. Replaying both samplers' extensions took 869 combined CPU seconds. Four favorable changes on a reused training panel justify a matched game test. They do not measure the effect on playing strength.

#### Does the extra draw improve whole games?

The [paired player](jepa_order_player.py) offers v115's move and up to eleven alternatives. For each sampled world it compares the entire menu using the same five-turn forecasts, history model and fixed pooling weights. Each policy can review 64 decisions. Only the first successful draw's stopping condition differs. The original rule requires the best alternative to gain at least 0.016 to continue. The new rule continues when at least one alternative reaches −0.01. Both require two valid draws in at most four attempts, a minimum gain of −0.01 in each draw and an average gain of at least 0.032 for the chosen move.

The [match runner](jepa_order_duels.py) runs the more permissive search first. Until the first different choice the original rule can reuse a prefix of those same samples. When choices diverge, it plays the original from the start and simulates independently after the split. The original native actor replays each distinct completed trajectory without simulations. The replay rebuilds the public hand estimates and checks the choices from saved forecasts. The [independent score check](jepa_order_replay.py) recomputes the pooled scores, draw sequence, stopping points and decisions using scalar arithmetic. It checks the first record while the experiment runs and all records when complete.

The primary comparison requires both seats of all 48 development deals across six formats. It counts draws and errors as nonwins and resamples by deal. Shared simulations reduce actual CPU use. Raw prompt counts for each policy estimate their separate work. This test does not use validation or either confirmation schedule.

The first seat completed with one distinct trajectory. The native replay verified that trajectory. The separate calculation checked 48 decisions across the two policies, 27 shared attempts and 252 move values, with a largest absolute discrepancy below 2 × 10⁻¹⁶. This is an implementation check. There is no partial win-rate estimate.

```sh
export PYTHONPATH="$run/v108:$run/v97:$run/v81:$PYTHONPATH"
python3 -B -m unittest test_jepa_order_player
python3 -B "$run/v114/test_jepa_order_replay.py"
python3 -B "$run/v108/jepa_order_duels.py" "$run" --register-only
python3 -Bu "$run/v108/jepa_order_duels.py" "$run"
python3 -B "$run/v114/jepa_order_replay.py" "$run"
```

### Does JEPA predict how an alternative changes the position?

The [forecast check](jepa_alignment.py) freezes the transformer with 5,259,604 parameters trained on 88,699 positions in the first eight shards. It excludes all 1,377 recorded interventions from those shards. The predictor forecasts the change caused by choosing a rival action. The moving-average encoder measures the change between the two simulated one-turn positions. The study compares their directions using cosine similarity, including a control that exchanges forecasts within the same action family.

The [screening study](jepa_alignment_study.py) fits on training shards 8–23 with separate matchup groups for setting thresholds. It checks on shards 24–37. The primary comparison adds directional agreement to an otherwise identical model with card scores and sizes of changes. Both policies must fit the five-turn shortlist's turn and prompt budgets on the check set. These measurements exclude the cost of running the transformer. Neither this study nor the resampling panel uses any confirmation deal.

The [independent audit](jepa_alignment_audit.py) reconstructs the four decision rules, votes, cost and primary comparison. A secondary diagnostic compares their rankings under the same measured work limits. It charges all previews and mandatory searches first, then spends 50%, 75% or 100% of both remaining budgets in priority order. A tie at the boundary gets a fractional vote. Future work is known only after simulation, so this diagnostic cannot select a live action.

Among 1,860 comparable pairs, the mean cosine between the observed one-turn change and the shorter forecast was 0.210. Exchanging forecasts within the same action family gave 0.107. For the longer forecast the means were 0.190 and 0.093. The model learned information about which way a position changes.

| Inputs to the screen | Rescues | Lost wins | Net | Active turns | Prompts | Within both limits |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| First boundary only | 43 | 2 | 41 | 9,865 | 93,438 | Yes |
| Add card scores | 45 | 3 | 42 | 10,463 | 96,597 | No |
| Add sizes of changes | 47 | 3 | 44 | 10,525 | 97,501 | No |
| Add directional agreement | 46 | 3 | 43 | 10,354 | 96,477 | No |

The independent audit reproduced all four rules on 2,388 checks. Adding direction changed nine recommendations. One helped, two hurt and six left the result unchanged. The difference in net rescues was −1 with a 95% paired interval of −5 to +2 over 110 matchup groups. The direction screen exceeded the 95,523 prompt limit by 954 even before charging for the transformer.

At equal measured limits the expected net rescues for direction versus magnitude alone were 24 versus 22 at half the remaining budget, 31 versus 33 at three quarters, and 43.53 versus 43 at the full budget. The ranking advantage is inconsistent. This version does not warrant a full-game promotion. The study isolates the direction features in one frozen model. It does not measure the effect of adding JEPA to the training objective.

```sh
python3 -B "$run/v68/jepa_alignment.py" "$run"
python3 -B "$run/v68/jepa_alignment_study.py" "$run" --register-only
python3 -B "$run/v68/jepa_alignment_study.py" "$run"
PYTHONPATH="$run/alignment-code:$run/v68:$PYTHONPATH" python3 -B -m unittest test_jepa_alignment_audit
python3 -B "$run/alignment-code/jepa_alignment_audit.py" "$run"
```

### Can a transformer tell which move changes a loss into a win?

The [extractor](jepa_swing_vectors.py) reads one visible menu. It subtracts v115's action representation from the alternative's, then does the same for their predicted states one and three turns ahead. The Small models each have 1,132,676 parameters and differ only in the weight of the JEPA loss. The Medium model has 5,259,604 parameters. All three saw the same 64 training matchups. Their weights stay frozen.

The [direction model](jepa_swing.py) fits regularized logistic regression on the 216 changes of winner among 2,838 interventions in the next 128 training matchups. Five folds grouped by matchup select the penalty. The [study](jepa_swing_study.py) checks 2,388 interventions from the remaining 112 scheduled training matchups, 110 with usable interventions. These matchups were previously inspected in other studies. Only the 201 changes of winner contribute to conditional log loss. All interventions count toward net rescues.

| Model | Future log loss | Action log loss | Win score log loss | Net rescues using future alone | Net using future to break ties |
| --- | ---: | ---: | ---: | ---: | ---: |
| Small control | 0.66836 | 0.66959 | 0.67849 | −6 | +10 |
| Small JEPA | 0.67311 | 0.67047 | 0.67801 | −4 | +13 |
| Medium JEPA | 0.67701 | 0.67118 | 0.68041 | −7 | +10 |

Lower log loss is better. The primary comparison of predicted future directions gave Small JEPA minus control **+0.00475 nats** with a paired 95% interval of −0.00320 to +0.01282 across matchups. The constant training prior scored 0.67959. The [independent audit](jepa_swing_audit.py) reconstructed all 5,226 menus, choices and outcomes, checked 90 live forecasts and reproduced all nine fits with a second optimizer.

Small JEPA proposed 607 eligible changes on its own. It recovered 12 losses and gave up 16 wins. Using it only when five-turn search and adaptive stopping disagreed recovered 19 and gave up six. The improvement over five-turn search was two net rescues with a paired 95% interval of −5 to +9. Accepting either search's recommendation without a learned tiebreaker yielded 29 rescues and 15 harms. These secondary checks use fresh samples of hidden cards for search. They offer no clear reason to change the player.

```sh
PYTHONPATH="$run/v83:$PYTHONPATH" SWING="$run" python3 -B -m unittest test_jepa_swing_vectors
python3 -B "$run/v83/jepa_swing_vectors.py" "$run" --register-only
python3 -B "$run/v83/jepa_swing_vectors.py" "$run"
PYTHONPATH="$run/v84:$PYTHONPATH" python3 -B -m unittest test_jepa_swing
python3 -B "$run/v84/jepa_swing_study.py" "$run" --register-only
python3 -B "$run/v84/jepa_swing_study.py" "$run"
PYTHONPATH="$run/v84:$PYTHONPATH" python3 -B "$run/swing-audit-code/jepa_swing_audit.py" "$run"
```

### Does learning from five successive turns improve action scores?

The [distillation test](jepa_distill_study.py) uses the same 5,226 training interventions as the direction study above. The [regression head](jepa_distill.py) sees the difference between two contextual action vectors and their predicted future vectors. Only the training target uses simulated states. It averages the difference in final result with the difference in position scores over five turn boundaries. Each boundary combines the two seats' forecasts and a joint estimate. Finished branches use their actual scores.

All three fits per backbone use the same inputs. The terminal fit learns the difference in final result alone. The placebo shuffles the five-turn contribution within each fitting shard. Each fit selects its penalty by final outcome error on five folds grouped by unordered matchup. There were 216 changes of winner in 2,838 fitting comparisons. Another 687 had tied outcomes and an absolute difference in average position scores greater than 0.032. All coefficients were stored before scoring the previously inspected 2,388 comparison interventions.

| Frozen backbone | Terminal MSE | Paired MSE | Shuffled MSE |
| --- | ---: | ---: | ---: |
| Medium JEPA | 0.083891 | 0.083861 | 0.083885 |
| Small JEPA | 0.083865 | 0.083837 | 0.083871 |
| Small control | 0.083820 | 0.083802 | 0.083846 |

The primary difference for Medium was −0.0000304 with a paired 95% interval of [−0.0001067, +0.0000434] across 110 matchup groups. Every fit chose the strongest available shrinkage. The Medium paired head gave a negative score to every alternative. Used to resolve search disagreements, it accepted only moves both searches approved, with 14 rescues and six harms. The terminal head recovered 15 and gave up six. None of the nine heads cleared 0.032 on any eligible move. The [independent check](jepa_distill_audit.py) reconstructed the coefficients' normal equations, all saved scores, votes and the primary interval.

```sh
export PYTHONPATH="$run/v140:$run/v84:$PYTHONPATH"
python3 -B -m unittest test_jepa_distill
python3 -B "$run/v140/jepa_distill_study.py" "$run" --register-only
python3 -B "$run/v140/jepa_distill_study.py" "$run"
python3 -B "$run/v142/jepa_distill_audit.py" "$run"
```

### Does remembering a previous play improve action ranking?

The [coverage check](jepa_memory_audit.py) counted all 246 target prompts in the 48 development deals. The source pointer in the Cantrip observation was empty on 183 of those prompts. In 145 cases the immediately preceding prompt was a spell cast by that seat on that turn and its card name was visible. A previous cast can supply useful context, although a triggered ability may have a different source.

The [memory](jepa_memory.py) keeps the last non-pass priority action the player took on this turn. It uses the actual play, including an override of v115. It expires on the next turn. A missing pass alternative or unsupported action clears the saved comparison. Opponent observations never enter the encoder. At the earlier prompt the model forecasts how playing that action instead of passing changes the future representation at the next boundary and two turns later. At the new prompt it forecasts the difference between the proposed move and v115's choice. Both sets of predictions refer to the same two turn boundaries.

The [classifier](jepa_memory_kernel.py) normalizes each forecast difference separately. The first version uses just the current pair of differences. The second adds an interaction with the kind of previous play, distinguishing land, spell and activation. The third instead interacts the current differences with the earlier predicted differences. The interaction is zero when no earlier comparison is available. A kernel computes the dot products of the outer products during fitting. The [live adviser](jepa_memory_live.py) converts the fitted model into a matrix and a linear term, so it can run without retaining the training examples.

The [comparison](jepa_memory_study.py) freezes the two Small transformers fitted on shards 0–7. On training shards 8–23, a change of winner occurs on 216 of 2,838 alternatives. These 216 outcomes fit the six classifiers. Five folds grouped by unordered matchup select the penalty. The primary comparison subtracts the current-only JEPA log loss from JEPA with memory on the 201 changed winners in shards 24–37. The same 110 training matchups have been inspected in earlier experiments. The 95% intervals resample matchups 12,000 times. Secondary comparisons include all 2,388 decisions for net rescues and consider the adviser alone or as a tiebreaker on the same two resampled searches.

Of 5,226 paired choices, 3,019 had an earlier action to compare with passing, including 1,374 of 2,388 in the check set. In that set 105 of 201 changes of winner followed an earlier action. All 60 target prompts missing a source pointer in the check set had a previous cast by the acting player on that turn. An earlier cast need not be the source of the current effect.

| Frozen backbone | Information added | Direction log loss | Net rescues alone | Rescues as tiebreaker | Wins lost as tiebreaker |
| --- | --- | ---: | ---: | ---: | ---: |
| Small JEPA | None | 0.67311 | −4 | 19 | 6 |
| Small JEPA | Action type | 0.67152 | −8 | 18 | 7 |
| Small JEPA | Earlier predicted differences | 0.67059 | −7 | 19 | 7 |
| Small supervised | None | 0.66836 | −6 | 16 | 6 |
| Small supervised | Action type | 0.66692 | −5 | 16 | 6 |
| Small supervised | Earlier predicted differences | 0.66686 | −5 | 16 | 6 |

The primary difference was −0.00252 nats with a 95% interval of [−0.00585, +0.00088]. JEPA with memory scored +0.00373 nats relative to supervised with memory [−0.00471, +0.01224]. Both intervals include zero. The JEPA tiebreaker with memory recovered losses on 17 deals and gave up wins on six. Relative to the same tiebreaker without memory it lost one net rescue [−3, 0]. These results give no reason to replace the current player.

The two current-only fits reproduced the earlier logits to within 0.000000000000002. The audit checked all six classifier gradients against the dense interaction matrices. It reconstructed 41 decision prefixes one move at a time using each player's own visible prompts. The maximum difference between live and stored logits was 0.000039. The 48 development deals contributed only to the separate prompt coverage count.

Run in the archived training environment.

```sh
export PYTHONPATH="$run/v102:$run/v101:$run/v100:$run/v84:$PYTHONPATH"
MEMORY_RUN="$run" python3 -B -m unittest test_jepa_memory test_jepa_memory_kernel
python3 -B "$run/v100/jepa_memory.py" "$run" --register-only
python3 -B "$run/v101/jepa_memory_study.py" "$run" --register-only
python3 -Bu "$run/v100/jepa_memory.py" "$run"
python3 -Bu "$run/v101/jepa_memory_study.py" "$run"
python3 -Bu "$run/v102/jepa_memory_audit.py" "$run"
```

### Which rescues disappear when search has to sample hidden cards?

The [vote comparison](jepa_vote_overlap.py) joins the same 2,388 training checks by observation, seed, seat, turn and actions. It credits zero on 2,187 unchanged winners. Among 201 changes of winner there were 80 potential rescues and 121 possible losses. Only these 201 received fresh simulations. One harmful change was outside the proposal menu. The fixed and adaptive searches on uniform draws jointly accepted 14 rescues and six harms. They disagreed on 15 rescues and nine harms. **Both declined 51 of the 80 rescues.** Adding the history sampler still left 44 rescues that all three declined.

| Five-turn score on the same menu | Rescues | Wins given up | Net | Deals with a rescue |
| --- | ---: | ---: | ---: | ---: |
| Recorded continuation used for the label | 53 | 7 | +46 | 45 |
| First usable uniform sample | 25 | 13 | +12 | 23 |
| Two-sample uniform rule | 23 | 12 | +11 | 21 |
| First usable history sample | 33 | 13 | +20 | 32 |
| Two-sample history rule | 30 | 11 | +19 | 27 |

The first sample and the recorded score each had to clear 0.032. The two-sample rule applies this threshold to the mean and rejects a gap below −0.01. The first uniform sample was missing for one rescue and four harms. The history sample was missing for three rescues and one harm. All seven recorded harms and 53 recorded rescues had first samples under both methods. The two versions of the recorded forecast differed by more than 0.000001 on eight rows due to different simulation caps. They agreed on every decision.

Relative to the recorded continuation, the first uniform sample cost 34 net rescues (paired 95% interval −48 to approximately −21) and the first history sample cost 26 (−40 to −13). Moving from one sample to the two-sample rule then cost one net rescue in each case (−9 to +7 and −8 to +7). The intervals resample all 110 training matchups. The recorded continuation includes the realized shuffle that generated the label, which a live player cannot know. This exploratory gap also includes future draws and changes in the simulated path. It cannot tell us how much improving hand inference alone can recover.

```sh
PYTHONPATH="$run/v102:$run/v101:$run/v100:$run/v84:$PYTHONPATH" python3 -B "$run/v104/jepa_vote_overlap.py" "$run"
```

### When can we trust the simulated advantage?

A rule that scores a simulation on the hidden cards used to label the outcome may learn signals that disappear when those cards are unknown. The [new fitting panel](jepa_crossed.py) starts with 4,215 training interventions. It requests fresh conditioned samples for all 317 that changed the winner, on 206 deals across 122 matchups. The engine follows the actual v115 prefix to the decision and uses the same resampled cards on both branches. It repeats the first eligible sample independently. The two existing search rules use the same draw order and can request different depths.

The [decision rule](jepa_trust.py) uses only the menu at that point, printed card characteristics, relative scores over a simulated path, and votes from the two searches. It takes the alternative when both searches recommend it. On disagreement it estimates whether a change helps given that it changes the winner. A positive estimate accepts the recommendation. No recommendation or no usable path keeps v115. An additional test requires a positive estimate even on agreement.

The [study](jepa_trust_study.py) freezes the controls, fits a regularized model on the fresh fitting samples and checks net rescues against accepting either search. The outcome join waits for the full fitting panel. It uses the same 2,388 previously inspected training checks as the direction study, with all 110 matchup groups in the paired bootstrap. The five missing paths among 201 changes of winner get the training prior for the probability comparison. Simulating only changes of winner saves work but prevents estimating average search cost or overall proposal rates.

```sh
PYTHONPATH="$run/v82:$PYTHONPATH" python3 -B -m unittest test_jepa_crossed
python3 -B "$run/v82/jepa_crossed.py" "$run" --register-only
python3 -B "$run/v82/jepa_crossed.py" "$run"
PYTHONPATH="$run/v85:$PYTHONPATH" TRUST_RUN="$run" python3 -B -m unittest test_jepa_trust test_jepa_swing
python3 -B "$run/v85/jepa_trust_study.py" "$run" --register-only
python3 -B "$run/v85/jepa_trust_study.py" "$run" --follow
```

### When should a simulation stop?

The [stopping policy](jepa_stopping.py) estimates the extra benefit and work of continuing at one, two, three, five and seven turns. It stops by turn nine. At a partial stop it scores the last boundary completed by both lines and charges for the requested work. The decision uses only the prefix available at that boundary.

The [study](jepa_stopping_study.py) works backward and uses four disjoint matchup folds for later stopping decisions. It fits on 3,129 eligible pairs and sets the price of work on 1,078 more. The underlying evaluators used all 24 training shards, including the calibration groups. A vote for an alternative costs 0.032 in the objective. The primary policy learns from outcome differences. A secondary policy learns from the nine-turn evaluator's forecast. Both use the lowest price that fits 95% of the five-turn turn and prompt budgets on calibration.

The table covers the same 2,388 previously explored training pairs across 110 matchup groups. Net is rescues minus lost wins on the recorded intervention. The 95% intervals compare each method with the switch rule by resampling whole matchups. Requests count first draws that would trigger verification. The first two work columns exclude that verification.

| Decision rule | Rescues | Lost wins | Net | Difference vs switch | Turns | Prompts | Requests |
| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| Switch | 43 | 2 | 41 | Reference | 9,877 | 92,536 | 144 |
| Stop using outcomes | 48 | 4 | 44 | +3 [−7, +14] | 10,852 | 97,520 | 309 |
| Stop using forecasts | 49 | 5 | 44 | +3 [−5, +12] | 9,968 | 87,905 | 283 |
| Forecast with a higher cutoff | 40 | 3 | 37 | −4 [−15, +6] | 9,968 | 87,905 | 129 |
| Learn when to verify | 23 | 1 | 22 | −19 [−33, −6] | 10,617 | 94,541 | 81 |

The primary policy exceeded both first-draw limits of 10,600 turns and 95,523 prompts. Forecast stopping stayed inside those limits but nearly doubled requests for second draws. The [audit](jepa_stopping_audit.py) charges a second selective search on the original trajectory as a proxy. This raises the forecast totals to 14,296 turns and 139,674 prompts, against 12,290 and 120,974 for switch. Actual cost and results depend on the new draw.

The [verification study](jepa_verification_study.py) learned whether to keep v115, request verification or continue. It saved requests at a substantial loss in net rescues. A simpler calibrated cutoff of 0.07317 on the forecast gap met all work limits, with no clear gain over switch. A [separate audit](jepa_verification_audit.py) reconstructs decisions and costs.

The [repeat study](jepa_repeat_panel.py) tests forecast stopping on both draws against switch with selective verification. It shares the earlier panel's conditioned draws and checks matching prefixes before extending incomplete paths. It joins outcomes only after all 201 interventions from 123 deals are available. These interventions were selected for changing the outcome, so the study cannot measure overall efficiency or full-game strength.

```sh
for script in v70/jepa_stopping_study v71/jepa_verification_study; do
  python3 -B "$run/$script.py" "$run" --register-only
  python3 -B "$run/$script.py" "$run"
  if [ "$script" = v70/jepa_stopping_study ]; then
    python3 -B "$run/v70/jepa_stopping_audit.py" "$run"
  fi
done
PYTHONPATH="$run/v71:$PYTHONPATH" python3 -B "$run/verification-audit-code/jepa_verification_audit.py" "$run"
JEPA_REPEAT="$run" PYTHONPATH="$run/v72:$PYTHONPATH" python3 -B -m unittest test_jepa_repeat test_jepa_stopping test_jepa_verification_policy
python3 -B "$run/v72/jepa_repeat_panel.py" "$run" --register-only
python3 -B "$run/v72/jepa_repeat_panel.py" "$run" --follow
```

### Can two changes reach new winning positions?

The [development audit](jepa_frontier.py) freezes 57 completed search runs, including repeated controls, and the original v115 reference. The resources player with turn checkpoints failed to win 29 of the 96 games. Other runs or v115 won ten of those. The remaining 19 were losses for v115 on 19 distinct deals. On nine, the resources player never changed v115's move. Omitting both original timing runs leaves the same 19. This is a selected sample. The observed overlap cannot establish a ceiling on playing strength.

For these 19 seats, the 24-player prefix archive has 147 distinct lines. None won after control returned to v115. A separate single-change experiment won one of 545 continuations, with one engine error. Playing Valakut before Stomping Ground changed the result on deal 40. Reversing the initial mulligan and keeping v115 thereafter won one of 19 games, on deal 47. These are realized continuations on the original deals. They use information available only for offline analysis.

The [ranking comparison](jepa_distance.py) uses the full 25 deals from the single-change experiment. It compares the 5.26M transformer trained on 38 paired and 25 additional trajectory shards with two other ways of ordering the same 725 legal alternatives. One score averages the cosine distance between the two predicted future embeddings at one and three turns. Another uses the signed difference in predicted win probabilities from the same network. The third is a fixed uniform shuffle. The program saves each ordering before attaching outcomes. With three tries per deal, distance found two winning changes across two deals, predicted value found zero, and the shuffle found two across two deals with one additional engine error. These previously inspected development labels are for exploration only.

The [two-decision experiment](jepa_compound.py) takes the first choice from each ordering on each deal. After merging identical choices there are 72 starting points. The original actor applies that move and finds the next distinct menu for the same seat within two more turns. Each method selects from that same menu using the acting player's view. Identical selections share a continuation. The engine checks the observation, teacher action, turn and seat before trying each alternative. Both seats use v115 otherwise. Results compare each line with the archived first move alone. A missed follow-up keeps the original result. This experiment measures whether another change can help on a selected line. A live player cannot choose its starting point by ranking future decisions.

```sh
python3 -B "$run/v62/jepa_frontier.py" "$run"
python3 -B "$run/v62/jepa_distance.py" "$run"
JEPA_DISTANCE_FIXTURES="$run" PYTHONPATH="$run/v62:$PYTHONPATH" python3 -B -m unittest test_jepa_compound
python3 -B "$run/v62/jepa_compound.py" "$run"
python3 -B "$run/v63/jepa_compound_check.py" "$run" --follow
```

Of 72 starting points, 70 had a follow-up. The methods disagreed on 34, requiring 109 distinct continuations in total. For all three ways of choosing the second move, one change rescued a loss, one gave up a win and 70 left the outcome unchanged. All three methods made the same choices on both consequential lines. When each method chose both moves on its own 25 lines, distance lost one win, value made no difference and the fixed shuffle rescued one loss. The lost win involved a later priority decision on deal 16. Only the rescue qualified for the adjacent follow-up recheck.

### Checking an activation and its target together

On development deal 25, seat zero had one life and the opponent had five on turn 11. v115 cast Rally at the Hornburg. The uniform comparison proposed activating Inventor's Axe instead. Following that activation with v115's target, Clockwork Percussionist, still lost on turn 12. Switching the target to Voldaren Epicure won on turn 11. Only one nonteacher target was available, so all three follow-up methods selected it. The initial move ranked 22nd by predicted embedding distance, 28th by predicted value and first in the fixed shuffle.

The [recheck](jepa_compound_check.py) tries 12 new conditioned samples per eligible consecutive pair that changes win credit. It keeps the teacher action, the changed first move alone and both changes together on the same hidden cards. An unfinished game through the following turn is inconclusive. A failed sample is unavailable. For the example on deal 25, the two-move line won and the other two lines lost in all 12 trials.

The [same-turn search](jepa_finish.py) looks at priority decisions during the acting player's first main phase and combat when either side has six life or less. An ordinary alternative must be available. It retains up to 12 legal slots, including actions with the same card name, and checks up to eight nonteacher follow-ups. It selects only a same-turn win in two independent samples with the same visible follow-up. If the real menu differs, it abandons the follow-up. A simulated win is contingent on the sampled opponent's hand and v115's response.

In a [targeted replay](jepa_finish_trial.py), the player selected the winning activation and target from the full four-option menu. Starting at the opening, it searched prompts 94 and 96 and chose the same sequence. Both runs describe a single example selected after inspecting outcomes. The [separate development comparison](jepa_finish_panel.py) omits deal 25 entirely. It tests the rule once per game on top of v115 in both seats of the other 47 deals. A recorded teacher game without an eligible prompt is unchanged by construction. All changed games require an independent replay of the selected actions. This search remains separate from the adaptive-depth player.

```sh
PYTHONPATH="$run/v64:$PYTHONPATH" python3 -B -m unittest test_jepa_finish
JEPA_FINISH="$run" PYTHONPATH="$run/finish-regression:$run/v64:$PYTHONPATH" python3 -B -m unittest test_jepa_finish_line
python3 -B "$run/v64/jepa_finish_trial.py" "$run"
python3 -B "$run/v64/jepa_finish_panel.py" "$run" --register-only
python3 -B "$run/v64/jepa_finish_panel.py" "$run"
```

On the other 47 development deals the same-turn search examined 138 opportunities and changed play in four games. No wins were gained or lost. The player won 46 of 94 games, with two errors counted as non-wins. The selected win on deal 25 did not generalize in this test. With only four changes, a zero observed difference provides little evidence about other matchups.

### Should v115 redraw more opening hands?

The [training reader](opening_training.rs) reconstructs each seat's initial seven, v115's first London mulligan decision and the cards it kept. It caches the 72 training lists to avoid recompiling them for each deal. A [separate check](jepa_sevens_audit.py) compares 96 opening decisions to the original opening executable. It also reads the first available turn-one owner hand and both hand sizes from the uniform training archive.

The [collector](jepa_sevens.py) uses the first 304 unordered matchups from the six training formats. For each matchup there are four deals with one order of the decks, four with the order reversed and four from the teacher-only batch. The [outcome join](jepa_london_data.py) pairs games with identical seat assignments and different winners. Of 3,648 scheduled games, 3,347 have decisive outcomes. The 301 others supply no ranking pairs.

The [model](jepa_london.py) estimates a score for keeping a seven relative to v115 taking a fresh hand. The training objective compares the difference between the two seats' scores in one shuffle with the difference in another shuffle. It fits only within an ordered matchup. If v115 redraws, the seven gets score zero and the identity of the next hand plays no part in the model. The live rule can request one additional redraw when the score falls below −0.15 in log odds. It cannot reverse a v115 redraw. All later mulligans and bottom choices stay with v115.

The [study](jepa_london_study.py) fits on 124 training matchups with 48 lists. Five folds grouped by matchup select the regularization strength. Each of 180 further matchups contains at least one of the other 24 lists. The primary measurement compares how well the model ranks the two shuffles for each player using only that player's first hand, seat, v115 decision and the open lists. It averages losses across seats and resamples all 180 matchup groups together. The simple control only knows whether the seat kept its first seven. Two more models add early mana constraints and card roles. The full model includes interactions with the opposing list. These comparisons measure predictive ranking. The effect of changing a mulligan requires actually playing the other branch.

The [development test](jepa_london_duels.py) compares the full model with the original resources player in 96 games. It reuses the audited result whenever the opening agrees. For a different opening it reruns the complete search and independently replays the decisions with the older opening executable. The [independent study audit](jepa_london_audit.py) fits all four heads with a Newton solver and reconstructs the paired log losses and the separate development experiment with v115 playing after the opening.

Of 7,296 hands, v115 kept 5,804 sevens, 1,421 sixes and 71 fives. Training produced 1,150 comparisons from 1,337 games and checking produced 1,707 comparisons from 2,010 games. Pairs share games. The bootstrap includes all 180 check matchups, including the 31 with no pair of opposite winners.

| Inputs | Held log loss | Loss when both sevens were kept | Extra redraws on 3,214 held keeps |
| --- | ---: | ---: | ---: |
| Keep indicator | 0.68971 | 0.69315 | 0 |
| Mana curve | 0.69341 | 0.70158 | 53 |
| Card roles | 0.68600 | 0.69175 | 122 |
| Roles and matchup | 0.68673 | 0.69195 | 118 |

The primary difference was **−0.00298 nats** with a paired 95% interval of −0.01196 to +0.00628. Using only comparisons where the player kept both first hands narrowed the difference to −0.00120 [−0.01131, +0.00944]. The model requested two extra redraws on development. With v115 continuing after the decision neither changed the winner. The four fits reproduced within 0.00000023 in every coefficient.

```sh
# Build the training reader from the version 86 native source alongside the frozen actors.
python3 -B "$src/build.py" --actor-output "$run/actor-opening-training"
PYTHONPATH="$run/v86:$PYTHONPATH" SEVENS_RUN="$run" python3 -B -m unittest test_jepa_sevens
python3 -B "$run/v86/jepa_sevens.py" "$run" --register-only
python3 -B "$run/v86/jepa_sevens.py" "$run"
PYTHONPATH="$run/v87:$PYTHONPATH" python3 -B "$run/sevens-audit-code/jepa_sevens_audit.py" "$run"
PYTHONPATH="$run/v87:$PYTHONPATH" python3 -B -m unittest test_jepa_london
python3 -B "$run/v87/jepa_london_study.py" "$run" --register-only
python3 -B "$run/v87/jepa_london_study.py" "$run"
PYTHONPATH="$run/v87:$PYTHONPATH" python3 -B "$run/london-audit-code/jepa_london_audit.py" "$run"
PYTHONPATH="$run/v88:$PYTHONPATH" python3 -B -m unittest test_jepa_london_duels
python3 -B "$run/v88/jepa_london_duels.py" "$run" --register-only
python3 -B "$run/v88/jepa_london_duels.py" "$run"
```

The independent opening executable agreed on all 96 initial hands and decisions across the six formats. The turn-one check matched the acting player's cards and both hand sizes in 1,215 of 1,216 recordings. The remaining recording first exposed a hand on a later turn, so it could not establish the opening.

Both extra redraws also preserved the original winner when the resources player continued. Independent native replays verified the two changed paths. The other 94 openings reused the audited controls, including one engine error. Both players won 68 of 96 development games against v115. There is no observed gain to justify changing the opening policy.

#### Opening cards and combinations

The [card model](jepa_opening_cards.py) starts from the frozen role score for the initial seven. For each card it subtracts the expected count in a random seven from the count offered. For each unordered card pair it subtracts the expectation without replacement, including different copies of the same card. The pair model learns 9,759 coefficients for the cards and combinations on the 48 fitting lists. The text model shares effects using Cantrip’s 64 public card-text features. The matched control permutes the vectors among names. v115 decides whether to keep a replacement. At play time, the model sees only the initial offer, seat, v115 proposal and public decklists.

The [ranking study](jepa_opening_cards_study.py) fit each correction on 1,150 comparisons. It checked 1,707 shuffle pairs with opposite winners, from 180 matchups including 24 other training lists. It reused the original split and compared the hands from each seat separately. A lower conditional log loss is better.

| Inputs | Overall | Seats playing a new list | Extra redraws on 3,214 keeps |
| --- | ---: | ---: | ---: |
| Frozen roles | 0.68600 | 0.68492 | 122 |
| Roles and names | 0.68809 | 0.68861 | 145 |
| Roles, names and pairs | 0.68874 | 0.68918 | 153 |
| Roles and text | 0.68478 | 0.68232 | 184 |
| Roles and permuted text | 0.68894 | 0.68747 | 187 |

The primary comparison of pairs against roles gave +0.00274 nats [−0.00017, +0.00567]. Text against roles gave −0.00122 [−0.00467, +0.00223], and text against permuted text gave −0.00415 [−0.00954, +0.00122]. The data leave the text advantage uncertain. The pair model proposed one extra redraw on development, preserving the outcome with v115 finishing.

The [text follow-up](jepa_opening_text_dev.py) was selected after the ranking comparison. The model changed three opening hands on development. Two actions matched the earlier London experiment and shared its verified continuations. The third required a new game with the resources player and a replay using the earlier executable. None changed the outcome. Both players won 68 of 96 games with one shared error counted as a nonwin.

The [fresh opening trial](jepa_opening_fresh.py) uses four training lists per format outside the 48-list fit. For each unordered matchup it deals 16 new shuffles with balanced play order. All three rules see the same 1,152 first decisions. For an extra redraw proposed by any rule, v115 plays the rest of the game from each choice. Other decisions have zero effect by construction. The primary measurement is the change in outright wins for text relative to v115 divided by all 1,152 decisions. A stratified bootstrap resamples matchups within formats. This estimates how changing one opening decision affects results under a v115 continuation. It does not measure a search player’s win rate.

```sh
PYTHONPATH="$run/v133:$run/v87:$PYTHONPATH" python3 -B -m unittest test_jepa_opening_cards
PYTHONPATH="$run/v133:$run/v87:$PYTHONPATH" python3 -B "$run/v133/jepa_opening_cards_study.py" "$run"
export PYTHONPATH="$run/v135:$run/v134:$run/v133:$run/v88:$PYTHONPATH"
python3 -B -m unittest test_jepa_opening_cards test_jepa_opening_text_dev test_jepa_london_duels test_jepa_opening_fresh
python3 -B "$run/v134/jepa_opening_text_dev.py" "$run"
python3 -Bu "$run/v135/jepa_opening_fresh.py" "$run"
```

The [independent opening check](jepa_opening_cards_audit.py) enumerated every physical card pair in each list, checked the four fitted models against the training objective and reproduced all five log losses. It also reproduced all 1,152 locked public decisions. Text proposed 55 additional redraws, permuted text 49 and roles 38. Their union covered 76 distinct offers.

To check the packaged evidence, run these commands with the training directory as the working directory and the archive location in `out`.

```sh
python3 -B "$out/v139/jepa_search_vote_audit.py" "$out"
PYTHONPATH="$run/v88:$PYTHONPATH" python3 -B "$out/v139/jepa_opening_cards_audit.py" "$out"
```

### Planning how to spend mana over two turns

The [planner](jepa_commitment.py) compares available lands or spells during the first 12 turns. For each possible start it assigns colored costs to distinct sources, allowing up to three spells in a turn. It estimates whether a land enters tapped and whether a newly played mana source will be available after untapping. An answer reserved for a reply consumes mana and a card in this calculation. The planner discounts the next turn by 0.68 and requires a score gain of 0.20 over the best sequence starting with v115's choice. These values are hand-set. The mana estimates approximate alternative costs, conditional sources, fetch lands and interruptions. The engine determines which moves are legal.

The [development comparison](jepa_commitment_duels.py) pairs the two-turn and one-turn rules against v115. Both also save combat tricks through empty priority windows. Each player replans on the new menu. If every decision agrees, the reference supplies the outcome. A change requires a fresh game and an independent replay in the original executable. The two variants share a changed trajectory only when every proposal also agrees on replay. The primary comparison is the two-turn player's outright win rate minus v115's, resampling both seats together by deal.

The two-turn planner changed 63 decisions across 31 games. It won 47 of 96 games, equal to v115 on these deals, recovering one loss and giving up one win. The paired 95% interval for the difference was −3.13 to +3.13 percentage points. One-turn planning won 46 games. Errors counted as nonwins, two each for v115 and the two-turn planner and one for the one-turn planner.

```sh
PYTHONPATH="$run/v73:$PYTHONPATH" python3 -B -m unittest test_jepa_commitment
python3 -B "$run/v73/jepa_commitment_duels.py" "$run" --register-only
python3 -B "$run/v73/jepa_commitment_duels.py" "$run"
```

### When a skipped spell comes back

The [recurrence analysis](jepa_recurrence.py) aligns all 6,603 training forks with the existing nine-turn trajectories. A retry means v115 chose the same action type and card name in a later priority window that turn. Copies of the same card can match. Matching both players' encoded views at the next boundary tests observed similarity. It cannot establish that later draws or hidden state are identical.

| One change to v115 | Alternatives | Changed winner | Recovered a loss | Gave up a win |
| --- | ---: | ---: | ---: | ---: |
| Pass instead of casting, then v115 retries | 831 | 14 | 7 | 7 |
| Pass instead of casting, no same-turn retry | 108 | 7 | 4 | 3 |
| Pass instead of activating, no same-turn retry | 133 | 23 | 12 | 11 |

All three rows require a known name for the original card. Each check records a single realized continuation on the original deal. Whether a retry occurs depends on play after the intervention. The rows describe different populations and cannot estimate a causal benefit from preventing retries. Fetch lands account for most of the skipped activations. Shuffling can change the outcome even if the underlying decision offers little average advantage.

The [timing rule](jepa_hold.py) continues to pass on a named instant until combat declarations, a response to the opposing stack, or the opponent's end step. It expires after the opponent's turn. The [evaluation](jepa_hold_panel.py) selected 90 interventions from training shards 24–37 with an eligible same-turn retry. It reconstructs the first skipped cast and the retry, then uses only current visible choices. The outcome comparison uses a single pass as the control. Each changed result and the first trial require a separate native replay. This is a conditional intervention test, so its score cannot estimate a full-game win rate.

On 79 deals from 54 matchups, v115 won 28 of the 90 continuations, a single pass won 31 and the timing rule won 30. Holding longer recovered three wins and gave up four against a single pass. The paired difference was −1.11 percentage points with a 95% interval of −7.06 to +4.60. Ten independent replays matched and all 90 interventions finished without an engine error.

```sh
python3 -B "$run/v74/jepa_recurrence.py" "$run" --register-only
python3 -B "$run/v74/jepa_recurrence.py" "$run"
PYTHONPATH="$run/v75:$PYTHONPATH" python3 -B -m unittest test_jepa_hold
python3 -B "$run/v75/jepa_hold_panel.py" "$run" --register-only
python3 -B "$run/v75/jepa_hold_panel.py" "$run"
```

### Does holding a combat trick across several decisions help?

The [timing policy](jepa_trick_line.py) delays a power boost or protection spell when v115 would use it on an empty stack outside an immediate combat opportunity. It can play a land or deploy a creature first. It recognizes main-phase bonuses and can spend a saved boost on an unblocked attacker. It can also redirect the boost or attack with an infect creature. It replans from each legal menu, with at most 32 changes per game. The opposing seat stays on the frozen v115 policy.

The [training scan](jepa_trick_training.py) covers the first 192 unordered matchups and four seeds each. The assigned deck takes account of the seed's starting-seat bit. Six lists had relevant spells. Among 120 seats playing those lists, two teacher games failed, 39 had no eligible delay and 79 had a first change. The 79 triggered seats span 74 deals and 28 matchups. In 78 cases the first alternative was passing. In one it was deploying a creature. The scan required a visible opportunity regardless of who won.

The [matched runner](jepa_trick_duels.py) compares one change, repeated changes through the first affected turn, and the policy for the rest of the game. It shares a trajectory only when the complete list of changes is identical. It matches every original observation to the first departure, rechecks each decision from the saved acting-seat prompts and replays the first case and every change in win credit with fresh native processes. The primary comparison is the full policy against the single change, resampling matchups. Failures and draws count as nonwins. The comparison measures the value of a sequence in a specific training population. It uses neither validation nor confirmation.

The [coverage check](jepa_trick_coverage.py) found 28 first opportunities during upkeep, 15 during the draw step and 36 in the first main phase. All were before combat on the acting seat's turn. At the next priority prompt for that seat in the same turn, 44 hands contained fewer copies of the named card, 25 contained the same count and ten had no such prompt. This cannot establish that a spell resolved. In the separate development trajectories, the rule proposed a first change on six seats. In all six the earlier segmented resources player had followed v115 up to and including that choice.

#### Does the second option change a spell's payment?

Mutagenic Growth accounted for 23 of the 25 unchanged counts. The [mode scan](jepa_cost_choices.py) looks for casts from hand with exactly one Phyrexian mana symbol in the printed cost, immediately followed by two mode options for the same seat and turn. On the first such prompt per seat, deal and spell in those training matchups, v115 selected option zero in 156 of 156 cases. There were 70 Gitaxian Probes, 46 Mental Missteps, 32 Mutagenic Growths and eight Apostle's Blessings. A deterministic sample retains up to 12 per name, for 44 comparisons.

The [paired replay](jepa_cost_replay.py) tests the other legal option, then follows v115. It measures the change in named copies and life at the next same-turn priority prompt, reports missing observations separately and records outright wins through the end of the game. It independently repeats both trajectories on the first case per card and every change in win credit. This is a training diagnostic. The two option indices alone do not establish what the engine charged.

The [short replay](jepa_cost_short.py) checks the shortest prefix per name from those 44 comparisons. Each started with one copy at 20 life. For Apostle’s Blessing and Mental Misstep, v115 still had one copy and 20 life at its next same-turn priority prompt. The other choice had zero copies and 18 life. Gitaxian Probe lacked a comparable follow-up on the original branch and Mutagenic Growth lacked one on the alternative branch. No win figures come from these four observations.

The [conditional payment rule](jepa_cost_gate.py) estimates which route is affordable using the acting seat’s floating mana and untapped permanents. It changes the option only above two life, when it finds enough mana for the other pips but cannot also cover the colored symbol. It models each permanent as a single source and treats fetch lands as any color, so this is an estimate. The rule was designed after the short checks. Its choices were saved before inspecting the win comparisons. It changes 82 of 156 options overall, including 30 of 32 for Mutagenic Growth. On the fixed 44 interventions, it changes 26 and retains 18. The full comparison counts all 44 and reuses the corresponding single-change or original trajectory for each. It resamples whole matchups and reports the difference against each fixed option. This measures one payment decision, with v115 playing the rest of the game.

```sh
export PYTHONPATH="$run/v124:$run/v123:$run/v122:$run/v121:$run/v120:$run/v119:$run/v118:$run/v90:$PYTHONPATH"
python3 -B -m unittest test_jepa_trick_line test_jepa_trick_duels test_jepa_cost_choices test_jepa_cost_replay test_jepa_cost_gate
python3 -B "$run/v118/jepa_trick_training.py" "$run"
python3 -B "$run/v120/jepa_trick_coverage.py" "$run"
python3 -Bu "$run/v119/jepa_trick_duels.py" "$run"
python3 -B "$run/v121/jepa_cost_choices.py" "$run"
python3 -B "$run/v123/jepa_cost_short.py" "$run"
python3 -B "$run/v124/jepa_cost_gate.py" "$run"
python3 -Bu "$run/v122/jepa_cost_replay.py" "$run"
python3 -B "$run/v123/jepa_cost_short.py" "$run" --check
python3 -B "$run/v124/jepa_cost_gate.py" "$run" --report
```

Across 44 training interventions in 26 matchups, the original choice won 22 and the alternate won 23. Of 32 cases with a comparable next priority prompt, the alternate left the player two life lower in all 32. In 17 cases only the alternate reduced the number of copies in hand. Both choices reduced it in the other 15. All four short checks matched the full runs, and ten independently repeated trajectories matched their originals.

The conditional rule changed 26 decisions but missed the only rescue, a Mutagenic Growth play. It preserved all 44 original win or loss outcomes. The single gain from always taking the alternate is too little evidence to recommend that policy. These are single interventions on training trajectories.

### Does paying life for an untapped land enable a better turn?

The [payment rule](jepa_land_payment.py) recognizes the optional two-life payment from the land’s printed text and the source pointer of a two-choice prompt. During the player’s main phase on an empty stack, it estimates the maximum total printed mana value of one or two permanent spells in hand. It assigns colored pips to distinct untapped sources, including floating mana. It pays only when adding this land improves that total and the player has at least seven life. This is an estimate. It omits variable and alternative costs, treats fetch lands as any color, and can miss restrictions and extra mana. The engine decides which casts are legal.

The [survey](jepa_land_survey.py) used the first 16 compact teacher training shards in batch one. It found 491 prompts in 196 games across 59 matchups. v115 declined every time. The rule chose payment 125 times. These counts reflect the packer’s deduplication. That survey motivated this rule.

For the [paired comparison](jepa_land_pairs.py) the decisions were frozen before reading the corresponding results from batch zero. The 75 training shards supplied 166 successful pairs across 153 deals and 89 matchups. The original and changed moves each used v115 for the rest of the game. Several interventions can share a deal. The paired estimates below count every decision, including cases where the rule abstains. The 95% intervals resample whole matchups across both deck orders. Pairs without a completed alternative are absent from this archive.

| Choice | Payments | Outright wins | Gains vs decline | Losses vs decline | Change in percentage points, paired 95% interval |
| --- | ---: | ---: | ---: | ---: | --- |
| Always decline | 0 | 58 | 0 | 0 | 0 |
| v115 | 1 | 58 | 0 | 0 | 0 |
| Pay for more permanent spells | 50 | 61 | 7 | 4 | +1.81 [−2.40, +6.17] |
| Always pay | 166 | 63 | 13 | 8 | +3.01 [−2.58, +7.89] |

On the 50 selected interventions, paying led to a cast attempt that turn in all 50, compared with 16 after declining. In all 50 the next prompt for the player showed two less life after accepting. Only 17 of those 50 had a next same-turn prompt in the decline branch. The record establishes neither spell resolution nor a clear win advantage.

The [coverage check](jepa_land_coverage.py) found 17 proposals in the 96 development seats. Five occurred after the search player had already diverged from v115. On the other 12 shared prefixes, search already paid four times. The [development player](jepa_land_duels.py) can accept an additional payment only before the first departure from v115 and only if the original search considered payment and declined. The player keeps all later search decisions. Six seats require new games, followed by independent native replay for each completed game. On the other 90 seats no new choice is possible before the policy hands control back to the archived search. Reusing these trajectories preserves the original errors as nonwins. This development experiment uses the segmented resources player as its control.

The rule won 65 of 96 games, compared with 67 for the control. It gained no wins and gave up two on separate deals, a difference of −2.08 percentage points with a paired 95% interval from −5.21 to 0. All six new games passed native replay. Each arm had the same one engine error. The training gains from a single decision followed by v115 did not carry over to this search player.

```sh
export PYTHONPATH="$run/v127:$run/v126:$run/v125:$run/v90:$PYTHONPATH"
python3 -B "$run/v125/jepa_land_survey.py" "$run"
python3 -B "$run/v126/jepa_land_pairs.py" "$run"
python3 -B "$run/v127/jepa_land_coverage.py" "$run"
PYTHONPATH="$run/v128:$run/v39:$PYTHONPATH" python3 -B -m unittest test_jepa_land_payment test_jepa_land_pairs test_jepa_land_duels
PYTHONPATH="$run/v128:$run/v39:$PYTHONPATH" python3 -Bu "$run/v128/jepa_land_duels.py" "$run"
```

The [combined player](jepa_payment_duels.py) checks both life-payment proposals while the segmented resources search and v115 agree. It changes at most one decision beyond the search. It can only change an option the search explicitly considered. The first intervention, whether a normal search move or either payment, ends eligibility. With no earlier departure, both the player and the search have seen the same sequence of prompts. If the land rule fires first, the combined player follows the land-only trajectory thereafter. The opening comparison found 87 unchanged search paths, six land-only paths and three new spell payments across the 96 development seats.

The spell rule consumes the previous cast and the two-option mode prompt. It reads life from the player token, checking it against the live actor when both are available. At the three new decisions it estimated no untapped mana sources and 18 or more life. The comparison preserves the 96-game denominator and uses the original executable to verify the changed games. The report requires the completed land-only panel.

```sh
export PYTHONPATH="$run/v131:$run/v128:$run/v39:$run/v127:$run/v126:$run/v125:$run/v124:$run/v123:$run/v122:$run/v121:$run/v120:$run/v119:$run/v118:$run/v90:$PYTHONPATH"
python3 -B -m unittest test_jepa_land_payment test_jepa_land_pairs test_jepa_land_duels test_jepa_cost_gate test_jepa_payment_duels
python3 -B "$run/v131/jepa_payment_duels.py" "$run" --register-only
python3 -Bu "$run/v131/jepa_payment_duels.py" "$run"
python3 -B "$run/v131/jepa_payment_duels.py" "$run" --report
```

The combined player finished with the same 65 wins as the land rule alone. The three extra spell decisions changed no outcomes. All nine changed games passed native replay and the same unchanged game failed. The 67-win search remains the development control.

### Do action preferences transfer across training matchups?

The [class comparison](jepa_class_transfer.py) groups moves by the original and alternative actions. A second grouping adds timing, the type of target and the public function of the card. The rule learns from 6,603 interventions on 304 training matchups, then predicts 6,364 interventions on new shuffles with reversed deck order. When scoring a matchup it excludes that matchup entirely from the earlier counts. The rule needs rescues on at least three other matchups, a net gain of at least three, a squared net count at least two above the number of changed outcomes and a net rate of 2% after adding 32 ties. The combined policy accepts a change if either grouping supports it.

| Grouping | Accepted | Rescues | Harms | Net rescues per 100 alternatives, 95% interval |
| --- | ---: | ---: | ---: | --- |
| Action family | 313 | 10 | 20 | −0.157 [−0.348, +0.016] |
| With context | 396 | 14 | 15 | −0.016 [−0.187, +0.156] |
| Either | 659 | 20 | 29 | −0.141 [−0.383, +0.094] |

The denominator includes abstentions. The intervals resample 296 whole reverse matchups with the learned votes held fixed. These are training diagnostics. They provide no support for promoting the combined rule. Across the 659 accepted changes, rescues occurred on 18 distinct deals and harms on 27.

The [pass analysis](jepa_pass_search.py) uses two earlier comparisons. The 2,388 training interventions include 493 suggestions to activate an ability after v115 would pass and 228 to cast a spell. Taking every such activation gained 18 wins and gave up 18. Taking every such cast gained eight and gave up 32. With hidden cards resampled, uniform five-turn search recommended six of the rescues and four of the harms among activations. The history sampler found nine rescues on eight deals and three harms on three deals. The 95% interval for its net count was 0 to 13. These findings are exploratory. The archived fixed-depth scores on realized continuations are reported separately from the sampled votes.

On development, 24 historical policies produced 266 distinct prefixes ending in an activation in place of passing. When both lines continued with v115, the activation regained 31 wins and surrendered ten. The 31 rescues affected only ten deals. Restricting the comparison to the very first departure from v115 leaves 26 activations, three gains and one loss. Distinct prefixes may count different paths through the same deal. Only a complete game test can measure the contribution to a deployed policy.

```sh
export PYTHONPATH="$run/v129:$run/v125:$run/v90:$PYTHONPATH"
python3 -B -m unittest test_jepa_class_transfer
python3 -B "$run/v129/jepa_class_transfer.py" "$run"
python3 -B "$run/v130/jepa_pass_search.py" "$run"
```

### Does knowing the action help allocate deeper simulations?

The [action-aware model](jepa_allocation.py) estimates the return from extending a one-turn preview. It combines the predicted gain above the selection margin with the signed outcome change for a recommended alternative and divides by predicted extra work. Its inputs include both action categories, turn, phase, opposing stack, duplicate options and properties of the teacher's card. The actual retry, later positions and realized cost are unavailable at selection time.

Each of three ensembles fits 128 extremely randomized trees on 1,911 eligible training pairs. Calibration reserves separate matchup groups from shards 0–23 to set thresholds. The depth evaluator had access to all 24 fitting shards. The [study](jepa_allocation_study.py) then examines the 2,388 previously explored training pairs in shards 24–37. The control without action features uses the same target. Imitation keeps the action features and predicts the deeper recommendation and work alone.

| First-draw policy | Rescues | Wins lost | Net | Difference vs switch, paired 95% interval | Turns | Prompts | Second draws requested |
| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| Switch | 43 | 2 | 41 | Reference | 9,877 | 92,536 | 144 |
| Action-aware | 38 | 2 | 36 | −5 [−15, +4] | 10,427 | 92,747 | 126 |
| Without action features | 37 | 2 | 35 | −6 [−17, +4] | 10,215 | 93,897 | 126 |
| Imitation | 41 | 2 | 39 | −2 [−8, +4] | 10,033 | 90,542 | 142 |

All four met the first-draw work limits. The [audit](jepa_allocation_audit.py) reproduced the context features from each original menu and traversed the exported trees independently. The primary comparison changed 56 votes. Six helped, eleven hurt and 39 left the winner unchanged. Adding action features to the same benefit model gained one net rescue with a 95% interval from −5 to +8. Neither result supports replacing switch. These estimates do not include the work of the second draw.

```sh
python3 -B "$run/v76/jepa_allocation_study.py" "$run" --register-only
python3 -B "$run/v76/jepa_allocation_study.py" "$run"
PYTHONPATH="$run/v76:$PYTHONPATH" python3 -B "$run/allocation-code/jepa_allocation_audit.py" "$run"
PYTHONPATH="$run/allocation-code:$run/v76:$PYTHONPATH" python3 -B -m unittest test_jepa_allocation test_jepa_hold test_jepa_commitment
```

### Inferring an opponent's hand across turns

The [hand sampler](jepa_hand_sampler.py) predicts a rate for each possible opposing card. The search engine draws copies without replacement in proportion to their remaining rates. A new model learns the probability of the whole hidden hand under this rule. The probability includes every draw order and the number of physical copies that produce the same hand. Training integrates over the time of the first unselected card in an exponential race. Evaluation sums the draw orders exactly with a subset recurrence. This measures the proposal before native conditioning, rejections or responses.

The [collector](jepa_hand_data.py) uses paired views from the six-format training trajectories. Only the owner's view supplies labels. The [inputs](jepa_hand_context.py) use the viewer's public counts, visible permanents, mana, card costs and text. The recurrent network links each possible card to its own earlier observations, with a reset for missing turns. It uses no card identifier as a learned feature. The snapshot control uses the same architecture with only the current view. The two networks each have 7,257 parameters.

The [comparison](jepa_hand_fit.py) trained on 39,062 hands from 48 training lists and scored 7,318 hands from 24 different training lists. Mixed pairs were omitted. The comparison excluded 138 failed games, 6,092 empty hidden hands, 58 sizes outside the supported range and 16 hands inconsistent with the visible pool. The latter 16 were in the fitting fold. The archived binary model had a different training sample and may have seen check decks.

| Sampler | Mean log probability of actual hand, nats |
| --- | ---: |
| Uniform by copy | −8.62185 |
| Archived binary model | −7.85742 |
| Binary model refitted on identical positions | −7.90058 |
| Whole-hand loss, one snapshot | −7.73036 |
| Whole-hand loss, up to four turns | −7.64473 |

History improved over one snapshot by 0.08563 nats per hand. The 95% interval was [0.05120, 0.11730] over 36 unordered matchup groups. This is about a 9% improvement in geometric mean probability. Five formats improved, while Modern declined by 0.01872 nats. The [audit](jepa_hand_audit.py) reconstructed every held hand and pool, recomputed the probabilities and paired intervals, and matched 549 live predictions within 0.000011 per rate. Shared decklists and repeated observations limit inference beyond this sample.

The [decision test](jepa_hand_panel.py) uses a [separate fit](jepa_hand_refit.py). The original fitting fold overlapped 62 of the 123 intervention deals. The new fit keeps only the first 24 training shards and their reverse seats, leaving 20,834 eligible hands from 675 games. Every matchup in shards 24 through 37 was excluded in both directions. Both players use the same simulated draw seeds, alternative, depth controls and voting rules. The primary comparison measures the difference in net rescues with the switch rule, combining 201 nonzero interventions with the other 2,187 zero effects. This is an exploratory training comparison. No validation games enter fitting.

The [full-game player](jepa_hand_game.py) uses the current visible prompt and the first observation on up to three preceding turns. It reverts to the existing uniform sampler if there are no hidden cards, the pool is incomplete or the hand size is unsupported. Each game creates fresh memory for one seat. The player logs every rate map. The native replay recomputes it before accepting a completed game. The comparison against `resources-segments` uses the same 48 development deals with both seats, position evaluator, segmented actor, 64-search budget and 0.029 margin. The shipped Guide Long and v115 are unchanged.

```sh
python3 -B "$run/v77/jepa_hand_data.py" "$run"
python3 -B "$run/v78/jepa_hand_fit.py" "$run" --register-only
python3 -B "$run/v78/jepa_hand_fit.py" "$run"
python3 -B "$run/v79/jepa_hand_refit.py" "$run" --register-only
python3 -B "$run/v79/jepa_hand_refit.py" "$run"
PYTHONPATH="$run/v80:$PYTHONPATH" python3 -B "$run/hand-audit-code/jepa_hand_audit.py" "$run"
python3 -B "$run/v80/jepa_hand_panel.py" "$run" --register-only
python3 -B "$run/v80/jepa_hand_panel.py" "$run"
# After both the uniform and history reports are complete
python3 -B "$run/v80/jepa_hand_panel.py" "$run" --report
JEPA_HAND="$run" PYTHONPATH="$run/v81:$PYTHONPATH" python3 -B -m unittest test_jepa_hand_game test_jepa_hand test_jepa_hand_player
python3 -B "$run/v81/jepa_match.py" "$run" "$run/hand-dev" --hand-history --watch --segments --condition --memo --profile resources --value both --budget 64 --first 1 --margin .029 --workers 1
python3 -B "$run/v81/jepa_campaign_report.py" "$run/dev" "$run/hand-dev" --workers 1 --versus "$run/resources-segments" --verify-all
```

With the switch rule, uniform sampling recovered 11 losses and surrendered six wins. History recovered 18 and surrendered six, an improvement of seven net rescues. The paired 95% interval was −2 to +16. Of the 201 nonzero interventions, 186 used the history model and 15 had no unknown cards. Five uniform decisions and four history decisions had no successful forecast. One additional decision in each arm had insufficient evidence. Results come from individual interventions on the training split.

#### Does the four-turn model help in complete games?

With the segmented resources search, the history model won 61 of 96 development games against v115. The corresponding uniform sampler won 67. The history model gained one win and lost seven, a difference of −6.25 percentage points with a paired 95% interval of [−11.46, −1.04]. The same Pioneer deal and seat failed in both runs and counts as a nonwin. All 95 completed games for each sampler passed native replay. The [separate recheck](jepa_uniform_recheck.py) reproduced the uniform trajectories in a temporary directory and matched the archived scores, formats, seats and decision counts. The original uniform report remains unchanged.

The [first disagreement analysis](jepa_hand_divergence.py) identifies the first choice on which the two players depart from each other. On 53 seats the players chose differently. Uniform alone overrode v115 at the first difference in 33 seats, including six of the seven lost wins and the one gained win for history. History alone overrode v115 in 19 seats, including the remaining loss. On one seat both picked different alternatives. Later play can change the result, so attributing a loss to just that first action would overstate the evidence.

A separate exploratory analysis uses the five-turn symmetric votes on the training interventions. Of the votes unique to history, 11 rescued losses and one gave up a win, for a net of +10 [4, 17] over uniform alone. Votes unique to uniform rescued three and gave up four, a net of −1 [−6, +4] over history alone. Accepting either vote would have recovered 37 losses and given up 15 wins, for 22 net rescues versus 23 for history alone. This calculation compares one alternative at a time. It uses a different search and cannot establish a gameplay benefit.

```sh
export PYTHONPATH="$run/v117:$run/v97:$run/v90:$PYTHONPATH"
python3 -B -m unittest test_jepa_hand_divergence
python3 -Bu "$run/v117/jepa_uniform_recheck.py" "$run"
```

### Does predicting cards together improve the opposing hand distribution?

The [two-component model](jepa_hand_mixture.py) starts from the same four-turn hand model. A shared recurrent network scores each possible card. A second head adds or subtracts a learned adjustment, giving two different sets of draw rates. The model pools the hidden states over the remaining physical copies to predict how often to use each set. It selects a single set for the entire hypothetical hand. The probability of the observed hand is the weighted sum of its two probabilities under sequential draws without replacement.

The control computes the same two sets and mixing probabilities. It normalizes each set by its total mass over the remaining copies and averages the normalized rates. It keeps this single set for the entire hand. At identical parameters this gives exactly the same first draw. Both methods account for removing drawn cards and for repeated copies. Only the mixture can vary the shared component between simulated hands.

The [fit](jepa_hand_mixture_fit.py) pins the earlier teacher-only fold, GRU checkpoint, code and hyperparameters. Both arms train for another six passes on 39,062 hands from 48 lists, with identical initialization, batch order, and number of parameters. Both last checkpoints are frozen before the [comparison](jepa_hand_mixture_report.py) scores 7,318 hands from 24 other lists. These six-format checks have been used before. They must stay separate from the counterfactual panel because the earlier fitting fold includes some of its deals.

The primary contrast uses the exact probability of each unordered hand, including the multiplicity of repeated names. It resamples the 36 unordered matchups together with all their hands, 12,000 times. Collapsing the frozen mixture at inference also tests the effect of the shared draw without retraining. The [audit](jepa_hand_mixture_audit.py) independently integrates the likelihood of each physical set with 96-point quadrature and recomputes the paired interval.

```sh
export PYTHONPATH="$run/v106:$run/v105:$run/v78:$PYTHONPATH"
python3 -B -m unittest test_jepa_hand_mixture test_jepa_hand
python3 -B "$run/v105/jepa_hand_mixture_fit.py" "$run" --register-only
python3 -B "$run/v105/jepa_hand_mixture_fit.py" "$run"
python3 -B "$run/v106/jepa_hand_mixture_report.py" "$run"
python3 -B "$run/v106/jepa_hand_mixture_audit.py" "$run"
```

Each fit had 7,699 parameters. Higher mean log probability is better.

| Sampler | Mean log probability of actual hand, nats |
| --- | ---: |
| Four-turn starting checkpoint | −7.64473 |
| Pooled control after six more passes | −7.67100 |
| Mixture after six more passes | −7.66822 |
| Same mixture weights, collapsed for prediction | −7.67707 |

The primary difference was +0.00279 nats, with a 95% interval of [−0.00557, +0.01126]. Against its own collapsed predictions the mixture gained +0.00886 [+0.00248, +0.01509]. Both fits fell behind the starting model, with a difference of −0.02348 [−0.05086, +0.00280] for the mixture. These results give no reason to replace the existing hand sampler. The independent integration agreed to within 0.0000023 nats on all hands. First-draw probabilities differed by at most 0.000000064 across 161,443 candidates when collapsing the same weights. The 891 one-slot hands agreed within 0.00000035 nats.

### Do card names or card text improve the hidden-hand model?

The [correction](jepa_hand_text.py) freezes the four-turn GRU. For each candidate card it adjusts the sampling logit using the 24 hidden features and a constant. The identity model learns one adjustment per observed card name and leaves unseen names alone. The text model projects Cantrip's frozen 64-dimensional card features through a shared matrix. Its matched control permutes those features among names. All three use 12 optimization steps, the same regularization and 39,062 hands from 48 training lists. We froze the models before the [comparison](jepa_hand_text_report.py) on 7,318 hands from 24 other lists.

| Public features | Mean log probability of the full hand |
| --- | ---: |
| History alone | −7.64473 |
| History and shuffled text | −7.64688 |
| History and text | −7.62593 |
| History and card identity | −7.61444 |

Higher is better. The primary text gain over shuffled text was +0.02095 with a 95% interval of [−0.00411, +0.04471] across 36 unordered matchup groups. Text beat history alone by +0.01880 [+0.00207, +0.03531]. The card-name gain over history alone was +0.03030 [−0.00230, +0.05847] in a follow-up comparison. All units are natural log probability per hand.

Of 344 candidate names on the check lists, 133 were unseen during fitting. A separate diagnostic revealed the rest of the hand and asked which unfamiliar physical copy was missing, accounting for repeated names. It covered 4,082 hands with at least two possible completions. Text gained +0.00099 [−0.01211, +0.01358] over shuffled text and lost 0.00574 relative to history alone. The [audit](jepa_hand_text_audit.py) checked 161,443 candidate rates, reproduced the hand and missing-card scores and compared 549 [live predictions](jepa_hand_text_live.py) from the observing seat. The evidence for a benefit specific to card text is weak.

#### Does the card-name gain carry over to the training decisions?

The [refit](jepa_hand_transfer.py) uses the same history checkpoint and 20,834 training hands as the original decision study. It learned adjustments for 604 names. Both directions of each test matchup were excluded from fitting. This control matters because 62 of the 123 comparison deals belonged to matchups used for the first identity fit. We selected these deals earlier for having a move that changed a result under v115. They are a diagnostic sample. The identity model was chosen after the first study, and the two studies share some observations.

The [measurement](jepa_hand_transfer_report.py) records each viewer's prediction before decoding the other player's actual hand. It uses both seats at each recorded turn boundary, with fresh memory per game. The secondary check matches each queried seat and turn once and skips missing turns. A boundary can precede a decision by several actions. These scores measure prediction of hidden cards at the boundary.

Across 4,430 scorable hands on 123 deals from 74 matchup groups, the mean log probability rose from −7.43723 to −7.37925. The gain was **+0.05797 [+0.01649, +0.09532]**. There were 607 empty or fully known hands and seven unsupported sizes. Standard accounted for 886 scores and had the largest improvement (+0.1711). Modern, Pioneer and Vintage had positive point estimates. Legacy and Pauper had negative estimates. Only 12 hands on four deals contained a hidden name absent from the refit.

Of the 201 queried turns, 12 had no matching boundary and 12 had no unknown cards. For the remaining 177 across 115 deals, the gain was +0.05602 [−0.01199, +0.12311]. The improvement across all hands need not extend to decisions that affect the outcome.

The initial 40-point integration check exceeded the 0.00001 tolerance on the same ten hands for each model. Some selected rates exceeded the total rate of all unselected copies by a factor of 70. The [recorded rates](jepa_hand_transfer_capture.py) retain each selected copy and the residual rate. The [separate integral](jepa_hand_transfer_verify.py) uses a 20-point rule on each of 19 intervals, beginning with [0, 1/1024] and doubling the upper endpoint through 256. This resolves rapid changes close to zero. It matched the exact subset recurrence to within 4 × 10⁻¹⁵ across every score. No cases, eligibility rules, model weights or tolerances changed.

```sh
export OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 VECLIB_MAXIMUM_THREADS=1
export PYTHONPATH="$run/v113a:$run/v113:$run/v112:$run/v111:$run/v110:$run/v109:$run/v78:$run/hand-audit-code:$run/v81:$PYTHONPATH"
python3 -B -m unittest test_jepa_hand_text test_jepa_hand_text_report test_jepa_hand_transfer test_jepa_hand_transfer_verify
python3 -B "$run/v109/jepa_hand_text.py" "$run"
python3 -B "$run/v110/jepa_hand_text_report.py" "$run"
python3 -B "$run/v111/jepa_hand_text_audit.py" "$run"
python3 -B "$run/v112/jepa_hand_transfer.py" "$run"
python3 -B "$run/v113a/jepa_hand_transfer_capture.py" "$run"
python3 -B "$run/v113a/jepa_hand_transfer_verify.py" "$run"
```

#### Do better hand forecasts improve decisions?

The [identity comparison](jepa_identity_panel.py) changes only the sampling rates in the five-turn search with the symmetric two-draw rule. It uses the original teacher prompt and previous prompts visible to the acting seat. Both policies use the same salts and action pair. Different sampling distributions can select different cards from the same random numbers. The first deal repeats with the new sampler and with the original one to check both reproducibility and agreement with the earlier run.

The first deal reproduced the original score gaps, stopping status, number of attempts and prompt count. Its adjusted rates differed from the original rates. Both runs with the adjusted rates returned identical forecasts.

Of 2,388 training interventions, 2,187 had no effect on the teacher outcome and one of the other 201 fell outside the broad menu. Only 200 need simulations for the net rescue comparison. The runner replays v115 to each decision, reconstructs both priors from the transcript and checks each vote with a second implementation before joining the recorded results. The primary comparison resamples all 110 matchup groups and the secondary comparison resamples all 406 deals, retaining the zeros. This diagnostic is conditional on the earlier training corpus. It cannot establish a full-game win rate.

```sh
export PYTHONPATH="$run/v116:$run/v111:$run/v97:$run/v90:$PYTHONPATH"
python3 -B -m unittest test_jepa_identity_panel
python3 -B "$run/v116/jepa_identity_panel.py" "$run" --register-only
python3 -Bu "$run/v116/jepa_identity_panel.py" "$run"
```

Adding card identity changed 16 votes across 16 deals. Nine changes helped and seven hurt. The new sampler recovered 32 losses across 28 deals and gave up seven wins. History alone recovered 34 across 29 deals and gave up 11. The net difference of +2 had a paired 95% interval of [−6, +10] over matchups and the same interval over deals. Five decisions had no usable draw and one had insufficient evidence with identity. History had four and one respectively. The two searches used 29,816 and 29,447 prompts. The [independent recount](jepa_distill_audit.py) recomputed the 200 eligible comparisons from the sampled traces.

#### Reviewing lands and activations during play

On the training panel, the identity sampler recovered ten losses and surrendered two wins by activating an ability when v115 would pass. Switching lands recovered seven and gave up two. Uniform sampling gave seven and four on activations and three and six on lands. These action classes were chosen after inspecting these results. Some interventions can rescue the same game.

The [review player](jepa_identity_review.py) leaves every accepted move and pending plan of the segmented resource player intact. It can compare up to three different land names twice per game. From turn five onward it can test up to three nonmana activations when both policies would pass, up to four times per game. Each type of review is allowed once per turn. Both draws use the card identity correction on up to four turns of public history. The forecasts use the symmetric five-turn rule.

The [full-game comparison](jepa_identity_duels.py) tests the combined player against the unmodified resource player by facing each against v115 on the same 48 development deals from both seats. Only the extra searches use the new sampler. The runner recomputes those priors and decisions during replay in the original actor. The primary measure is the change in outright win rate with both seats resampled together. Draws and errors count as nonwins. Testing these two classes together cannot isolate the effect of the sampler alone.

```sh
export PYTHONPATH="$run/v141:$run/v111:$run/v108:$run/v92:$PYTHONPATH"
python3 -B -m unittest test_jepa_identity_review
python3 -B "$run/v141/jepa_identity_duels.py" "$run" --register-only
python3 -Bu "$run/v141/jepa_identity_duels.py" "$run"
```

### Should the search combine two beliefs about the opponent?

The [combined rule](jepa_pool.py) runs five turns under each prior. It uses the same pseudorandom stream for both. Each search can decline after a weak first result. When a simulation fails, a later successful sample keeps its own random seed. The player averages available advantages within each seed, then averages across distinct seeds. To change v115's action, at least one prior must already approve the alternative under its own two-draw rule. The combined vote must include two or more distinct seeds, have mean advantage at least 0.032 and no advantage below −0.01. On a fallback the player uses a single uniform search. The procedure can evaluate one proposed alternative without knowing the true opposing hand.

The [frozen comparison](jepa_pool_plan.py) reuses both samplers' fixed five-turn forecasts on the same wide shortlist. The [analysis](jepa_pool_report.py) locks all votes before attaching outcomes. There are 2,388 interventions on 406 training deals, of which 2,187 have zero effect regardless of the choice. Of the other 201, one falls outside the shortlist. The vote and work counts below refer to the 200 eligible decisions that changed the winner. They cannot estimate search cost across an entire game.

| Sampler | Recovered | Wins lost | Net | Distinct deals with rescues | Prompts on scored paths |
| --- | ---: | ---: | ---: | ---: | ---: |
| Uniform | 23 | 12 | 11 | 21 | 25,238 |
| History | 30 | 11 | 19 | 27 | 25,779 |
| Combined | 26 | 11 | 15 | 24 | 48,800 |

The primary difference was +4 net rescues for combined versus uniform, with a paired 95% interval of −2 to +10 across all 110 matchup groups. Combined versus history was −4 [−10, +1]. The latter is secondary. The combined rule used 1.89 times as many simulated prompts as history. No full-game run of the combined rule is justified by these data.

The [live test](jepa_pool_replay.py) repeated the first eligible decision of the first three eligible cases using the native actor. Both priors, forecast paths, and final choices matched. The [independent audit](jepa_pool_audit.py) reconstructed the five-turn scores from the three evaluators at each available boundary, recomputed all 402 sampler decisions, verified the observed outcomes against the original training branches and reproduced the primary interval.

```sh
PYTHONPATH="$run/v90:$PYTHONPATH" python3 -B -m unittest test_jepa_pool test_jepa_hand_player test_jepa_resample
# The original registration preceded the final history result. Preserve its settings.
python3 -B "$run/v90/jepa_pool_plan.py" "$run"
python3 -B "$run/v90/jepa_pool_replay.py" "$run"
python3 -B "$run/v90/jepa_pool_report.py" "$run" --follow
python3 -B "$run/v90/jepa_pool_audit.py" "$run"
```

### Does the hand estimate help on moves missing from the shortlist?

The [training breakdown](jepa_spare_study.py) splits the existing five-turn votes by whether the resource player normally considers that move. This is a post hoc analysis. Of 2,388 training interventions, 2,187 had tied outcomes and one differing alternative fell outside both menus. Each bootstrap resamples all 110 matchup groups, including groups with zero effect.

| Menu | Decisions with different outcomes | Uniform rescues / wins lost | History rescues / wins lost | History minus uniform, net and 95% interval |
| --- | ---: | ---: | ---: | ---: |
| Original shortlist | 127 | 12 / 7 | 14 / 7 | +2 [−5, +9] |
| Added alternatives | 73 | 11 / 5 | 16 / 4 | +6 [+2, +11] |

History rescued losses on 14 distinct deals in the added set. Multiple decisions on one deal can change the same outcome. These counts do not estimate a playing win rate.

The [additional search](jepa_spare.py) runs only when the segmented resource player keeps v115's choice and has no outstanding plan. It removes the usual shortlist and any alternatives already searched at that prompt. It can try one extra menu per turn and role, up to 12 menus per game. The original 64-search budget stays separate. A change needs two successful samples and the same margin and floor as the fixed five-turn player. The only difference between the two challengers is the hand sampler used for those extra choices.

The [development comparison](jepa_spare_duels.py) plays both challengers against v115 in both seats on all 48 development deals. It checks each simulated decision against the live prefix in a second engine. An independent game in the original executable recomputes the policy from recorded forecasts and checks final outcomes, including errors. The primary estimate is the difference in outright win rates between history and uniform, with paired resampling by deal. Comparisons with the original segmented player are secondary. These games are excluded from confirmation.

```sh
export PYTHONPATH="$run/v92:$PYTHONPATH"
JEPA_PATH_NATIVE="$run" JEPA_WINDOWS_RUN="$run" python3 -B -m unittest test_jepa_spare test_jepa_path_player test_jepa_hand_player test_jepa_windows
python3 -B "$run/v92/jepa_spare_study.py" "$run"
python3 -B "$run/v92/jepa_spare_duels.py" "$run" --register-only
python3 -Bu "$run/v92/jepa_spare_duels.py" "$run"
```

### Which moves never reach the evaluator?

The [coverage audit](jepa_coverage.py) reconstructs each legal menu on the first 38 uniform training shards. It checks whether the initial shortlist includes the recorded alternative before any budget, deduplication, simulation, or score test. The 6,603 interventions on 1,120 deals include 222 rescues and 296 losses. Guide Long's initial shortlist includes 118 of the rescues. The more flexible resources player includes 136.

The [additional search](jepa_windows.py) considers spells and non-mana abilities before a land drop. It also considers activating an ability before casting or passing. It excludes actions already on the resources shortlist and ranks activations first. A maximum of three alternatives per menu adds 1,544 recorded opportunities, including 57 rescues on 46 deals and 53 lost wins. This counts candidate coverage. Most extra actions would leave the winner unchanged.

The following diagnostic uses the two real continuations at the next turn boundary when both exist. The decision threshold is 0.032. Before a land drop or spell, the score averages the seven Guide Long heads in their original blend and the joint evaluator of the two simulated seats. When v115 passes, the score uses the Guide Long blend alone. The rules were chosen after exploring this sample. This estimates neither hidden-world robustness nor full-game playing strength.

| Before v115 would | Paired continuations | Recommended | Rescues | Lost wins |
| --- | ---: | ---: | ---: | ---: |
| Play a land | 322 | 42 | 12 | 0 |
| Cast a spell | 67 | 14 | 2 | 0 |
| Pass | 1,013 | 179 | 19 | 5 |

During a game the policy first runs the original resources search. It only checks extra moves when the main policy retains v115's move without a pending commitment. At most 12 extra checks can run, with no more than one per category per turn. They use a separate budget and do not consume ordinary probes. Each change needs two successful paired samples, a mean gain of at least 0.032 and neither gain below −0.01. The native actor supplies both perspectives exclusively on conditioned simulations. Replay checks the actual visible menu, actor, salted trials, blended scores and action. The comparison also checks that the main policy agrees with the matched control until the first additional move.

The v53 run uses the archived segmented actor with the same 64 ordinary decisions and 0.029 base threshold as `resources-segments`. The control won 67 of 96 development games against v115. The paired comparison measures the combined effect of the extra search and its evaluators. Only the development split can use the forecast cache.

In the completed test, 626 additional proposals led to 88 changes across 49 games. Three losses became wins and three wins became losses. The paired change was 0 percentage points [−4.17, +4.17]. The resulting 67 wins, 28 losses and one engine error include 95 independent native replays. The extra windows did not earn promotion.

```sh
python3 -B "$src/jepa_coverage.py" "$run" "$run/coverage-38"
JEPA_WINDOWS_RUN="$run" python3 -B -m unittest test_jepa_windows
python3 -B "$src/jepa_match.py" "$run" "$run/windows-dev" --windows --watch --segments --condition --memo --profile resources --value both --budget 64 --first 1 --margin .029 --workers 1
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/windows-dev" --versus "$run/resources-segments" --verify-all
```

### Learning which alternatives to simulate

All acquisition jobs use `train.json`. For the [paired comparison](jepa_active.py) both decks must also be in the fitting portion of that corpus. Each deal is replayed separately for active collection and uniform control. The arms must agree on the teacher result, all root observations, choices and turn boundaries. The original reservoir sampler selected turns first. The new uniform control selects up to five alternatives directly from each deal's deduplicated candidate set. Its rate can differ from the historical rate.

1. Run v115 in both seats. Save one checkpoint per eligible turn, remove duplicate menu entries, and deduplicate identical observations with the same seat and action pair. Number choices, menus wider than 32 options and changing a land play to passing are outside this experiment.
2. Allocate 60% of proposal mass to the losing seat, 20% to the winning seat and 20% equally to all alternatives. Redistribute an unavailable stratum across the full pool. Fixed-size probability-proportional sampling caps individual inclusion probabilities at one. The proportions describe the proposal, so final completion counts can differ. On draws there is no losing seat preference.
3. The [impact predictor](jepa_impact.py) uses visible input, the two legal actions and forecasts from the frozen 5.26M-parameter transformer. Five bootstrapped networks predict rescue, harm, no change and remaining work. Priority is estimated rescue probability plus half the harm probability and half the ensemble standard deviation of that weighted benefit, divided by estimated work. Work is measured in remaining turns including the current turn. The experiment measures actual CPU time separately.
4. The first trial scores up to 48 alternatives, simulates 14 through the next boundary, advances eight to the third boundary, and requests up to five finishes. Early terminals count at the stage that produced them. Matching the teacher's visible boundary reduces priority to 3.5% of its earlier value. Identical views still have support. The [second proposal](jepa_acquisition.py) uses budgets of 32, 10, six and five. It learns a smoothed prior for each action transition and uses the paired boundary values to update priority.
5. Store the conditional inclusion probability at each stage and their product along each selected path. The audit replays the draws and checks survivors and terminal records. Only completed decisions can update the proposal head. For refitting, self-normalize inverse probabilities within each deal and scale the active training contribution to its effective sample size. This targets equal deal weight, trades some bias for stability and cannot correct engine errors or missing support. The report retains the unmodified inverse weights for diagnostics. Never turn a screened branch into an unchanged label. Uniform controls remain separate from fitting.
6. [Recheck every apparent rescue](jepa_active_verify.py) in both arms against up to five fresh hidden worlds. Require identical root bytes and base action. Each pair uses one hidden draw, the same random stream and v115 for both continuations. An alternative needs at least three complete pairs and a net gain of at least two outright wins to count as supported. This is a screening criterion with substantial uncertainty. Incomplete samples and reversals are recorded separately.

The [comparison report](jepa_active_report.py) counts starts, completions, shorter screened simulations, errors, and rescues and harms per CPU-hour. A paired bootstrap resamples whole deals. CPU includes the teacher game, branch continuations, and per-deal model inference. It excludes worker initialization, archive compression, model training, and the separate hidden-world study. The latter reports its additional cost and supported discoveries per combined CPU-hour. The [inventory](jepa_yield.py) deduplicates card observations across shards, reports the subset used by deck-disjoint training and checks prediction calibration on uniform controls.

The native `bulk-policy-full125` mode skips checkpoints and forks. The bulk and active collectors transfer length-prefixed binary Cantrip observations with JSON metadata. The original uniform corpus uses batch zero. Later batches are reserved for bulk data when using `--bulk`. Use separate immutable run directories for each version of the selector. The example below assumes a completed medium pilot and an archive with at least 88 matchup groups. The original active executable is archived as `actor-stages` and the direct binary encoder as `actor-bulk`. The current Rust source supports both modes.

```sh
python3 -B "$src/jepa_bulk.py" "$run" --batch 1 --workers 2
python3 -B "$src/jepa_impact.py" "$run" "$run/impact-1" --model-name cards-medium-8 --limit 88
python3 -B "$src/jepa_active.py" "$run" "$run/active-1" --selector impact-1 --count 48 --workers 3
python3 -B "$src/jepa_active_verify.py" "$run" "$run/active-1" "$run/verify-1"
python3 -B "$src/jepa_impact.py" "$run" "$run/impact-2" --model-name cards-medium-8 --limit 152 --extra "$run/active-1"
python3 -B "$src/jepa_active.py" "$run" "$run/active-2" --selector impact-2 --start 48 --count 48
python3 -B "$src/jepa_loser.py" "$run" "$run/active-2" "$run/mixture-2" --workers 1
python3 -B "$src/jepa_supported.py" "$run" "$run/active-2" "$run/mixture-2" "$run/verify-2"
python3 -B "$src/jepa_yield.py" "$run" "$run/yield.json" --limit 13 --active active-1 active-2
python3 -B "$src/jepa_match.py" "$run" "$run/impact-dev" --watch --segments --condition --memo --profile resources --value both --budget 64 --first 1 --margin .029 --transformer cards-medium-8 --impact impact-1
python3 -B "$src/jepa_match.py" "$run" "$run/impact-control" --watch --segments --condition --memo --profile resources --value both --budget 64 --first 1 --margin .029 --transformer cards-medium-8
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/impact-dev" --versus "$run/impact-control"
python3 -B "$src/jepa_match.py" "$run" "$run/impact-leaf" --watch --segments --condition --memo --profile resources --value both --budget 64 --first 1 --margin .029 --transformer cards-medium-8 --card-mode leaf
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/impact-leaf" --versus "$run/impact-dev" "$run/impact-control"
```

In live play the optional impact head supplies only the estimated difference between rescue and harm probabilities. The player has no access to the collection outcome, future observations, or the actual hidden draw. The bounded adjustment still requires the search to find supporting evidence. The default player is unchanged.

With the same medium transformer, weights, search and seat assignments, the impact head changed moves in 16 of 96 development games. It gained two wins and lost none, for 61 wins against v115 with the head and 59 without. Both runs had the same two engine errors, counted as nonwins. The paired 95% bootstrap interval for the difference was 0 to +5.2 percentage points. Only two deals changed winners, both in seat zero. This comparison tests the impact head. Both players use the same JEPA checkpoint.

On both deals the first disagreement concerned activating a land. The impact head predicted a low chance of changing the result and made a smaller adjustment to the forecast than the ordinary action scorer. A third control, `impact-leaf`, keeps the transformer for evaluating simulated positions and removes action score adjustments altogether. This separates the value of the extra predictions from the effect of reducing their influence.

The position-only player won 63 games, lost 31 and had two engine errors. Removing the ordinary action adjustment gained four wins with none lost. Removing the impact adjustment gained two with none lost. The respective paired 95% bootstrap intervals were +1.0 to +8.3 and 0.0 to +5.2 percentage points. Only four and two deals changed results. Two-sided exact sign tests on those deals give p = 0.125 and 0.50. The control without a transformer won 67 of the same 96 games. Adding the position score gained two wins and cost six, including one engine error. These comparisons use `cards-medium-8`. They are separate from the matched training runs with and without the JEPA loss.

The `impact-isolate.py` audit replayed all four players on each of the 11 development games where any pair differed in win credit. All 44 replays in the original actor matched on winner, turn, life totals and engine error. The control encountered one error and the transformer players two each. All errors counted as nonwins. The control gained eight wins over the ordinary action player [2.1, 14.6 percentage points] and six over the impact player [1.0, 11.5 points]. Exact sign tests give p = 0.021 and 0.070 respectively, before any correction for the six pairwise comparisons.

### Measuring the return from verification

The [simple baseline](jepa_loser.py) draws up to five alternatives directly from the same legal set. It gives each eligible losing-seat choice the same share of 60%, each winning-seat choice the same share of 20%, and every alternative the same share of the remaining 20%. There is no model scoring or intermediate filter. Its random stream differs from the other arms. This control was specified after generation two had begun collecting training games, before comparing results. All three arms replay the same deals from training groups with both decks in the fitting fold.

The [three-way comparison](jepa_supported.py) checks the teacher and candidate pool, replays the sampling logs and pays for an independent verification of each discovery in each arm. It uses the same salt stream for the same visible decision. CPU includes verification attempts, even when resampling fails. The primary metric is supported rescues per combined CPU-hour. Distinct deals with at least one supported rescue measure how much a result depends on multiple decisions from the same game. The 95% intervals use 10,000 paired bootstrap draws of whole deals, retaining failed teacher runs and their CPU cost. Two arms can have overlapping discoveries. Do not add their totals together.

Each verification gets a 600-second wall-clock limit. This protects collection against exceptionally slow continuations. Contention can increase the insufficient count, so an unavailable result supplies no evidence of harm. A separate `--segmented` diagnostic retries the first panel using the playing policy's checkpoints after resolutions. Its counts do not replace or augment the main panel.

On the second panel of 48 matched training deals, all three arms saw the same 27,378 eligible choices. Four teacher games failed. The full comparison is in `verify-2/result.json` in the campaign evidence.

| Sampler | Completed pairs | Raw rescues | Supported | Inconclusive | Reversed | Insufficient | Supported deals | Combined CPU seconds | Supported per CPU-hour |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Learned | 272 | 13 | 2 | 5 | 3 | 3 | 1 | 2,035.76 | 3.54 |
| Losing-seat mixture | 219 | 6 | 0 | 3 | 2 | 1 | 0 | 1,489.68 | 0 |
| Uniform | 219 | 6 | 0 | 3 | 1 | 2 | 0 | 1,227.49 | 0 |

Both supported decisions came from one deal. Against either control, the paired 95% interval for the learned sampler's advantage spans 0 to 12.01 supported rescues per CPU-hour and 0 to 6.01 distinct supported deals per CPU-hour. The data do not establish that it is more efficient. Unavailable hidden samples accounted for 24, 10 and 19 attempts respectively. The comparison measures training data yield and does not estimate playing strength.

### Blind move-ranking pilot

The [judge exercise](jepa_judge.py) uses training matchup groups 152 through 191, excluding the internal holdout. The first two proposal models were fitted without these groups. A deterministic hash selects up to one priority choice per deal from completed paired interventions involving casting or activating. Only menus with two distinguishable, named options qualify. Their display order is randomized independently. The viewer gets the acting seat's visible card summary and local card text. Compression can omit information such as the exact ability, event history, deck size, permanent counters and stack targets. The answers are frozen before unblinding. After each root choice the v115 policy plays both sides. The result is a test of isolated decisions, independent of both discovery efficiency and full-game strength.

```sh
python3 -B "$src/jepa_judge.py" "$run" "$run/judge-1" --count 16
cat "$run/judge-1/questions.txt"
python3 -B "$src/jepa_judge.py" "$run" "$run/judge-1" --answer "$choices"
```

### Search variants

The [turn policy experiment](jepa_intent.py) compares two ways to continue after a decision that the resources search leaves to v115. One plays v115 throughout. The other uses the acting seat's visible menus to decide when to wait, cast a spell, declare an attacker or choose a target. It can save a combat trick for an attacker that gets through, respond to a threat or deploy a creature before using removal. The policy runs separately in each sampled world. Each time the policy changes a move, the simulator discards the rest of that sequence and generates the next menus again from the revised prefix on the same hidden draw.

Allow up to three further changes over the next eight prompts for that player this turn. v115 continues afterward. Each forecast covers the current turn and two more turns. Require two paired samples with mean gain at least 0.024 and neither gain below −0.01. In the real game the same rule reads the actual menus. The audit checks the teacher and alternative at the root, the two sampling salts, the causal sequence in each sample and the recorded follow-up moves. Full native replay checks unchanged follow-up prompts as well. The development control is `beam-base`, which uses the same segmented actor, resources settings and budget.

```sh
python3 -B "$src/jepa_match.py" "$run" "$run/intent-dev" --intent --workers 2 --watch --condition --segments --memo --profile resources --value both --budget 64 --first 1 --margin .029
JEPA_INTENT_RUN="$run/intent-dev" python3 -B -m unittest test_jepa_intent
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/intent-dev" --versus "$run/beam-base" --verify-all
```

On the 96 development games, the turn policy accepted 22 of 156 proposals and changed play in 18 games. The first difference always came at a policy intervention. The player won 66 games against v115 and the resources control won 67. Both had the same engine error. The paired change was −1.04 percentage points with a 95% interval from −3.13 to 0. No game turned into a win. The only win lost was deal 17, seat 1. Replaying both sides of that comparison in the original executable confirmed the winners and life totals on turn 31. The policy passed on Swords to Plowshares five times across three plans. It passed twice on turn 13, twice on turn 16 and once on turn 18.

To isolate the outcome changes, replay the common prefix through move 3, then add one change at a time and hand control back to v115. The second pass on turn 13 switched a win to a loss. The second pass on turn 16 restored the win. All changes through the Wasteland activation on turn 22 still left v115 a winning continuation. The final change, activating Psychic Frog in place of passing at prompt 345, lost the game. That decision came from ordinary search. The control retained its win at every tested prefix after the common opening.

The short forecast estimated that activating Psychic Frog would improve the score by 6.16 percentage points, above the 4.7-point margin. A separate replay of this prompt reproduced the original search scores, choice and review with the same actor and weights. Extending the same two draws reduced the estimated advantage to 2.86 and 2.30 points. Averaging the short and long scores gave 4.37 points. Both new approaches passed. This example was selected because the winner changed, after the v54 policies were fixed. It illustrates how they can prevent a loss on this trajectory. It provides no estimate of the overall effect or of the advantage of averaging over looking farther.

The [follow-up audit](jepa_intent_trace.py) aligns the player's next prompts in each simulated turn and the realized game. In 8 of 19 follow-ups, both sampled plans chose the same named move over the same named teacher move using the same rule. Seven matched on one sample and four on neither. Only one follow-up matched both simulations on the entire visible sequence after the initial decision. In 16 cases neither simulation matched the player's current hand. A missing prompt counts as a mismatch. A contingent rule can legitimately adapt to a different observation. The question is whether an earlier evaluation of the whole plan remains useful after new information arrives.

The [fresh comparison](jepa_intent_recheck.py) reconstructs all 19 live positions and checks every earlier change and observation. The search receives the visible menu, draws two new conditioned samples, and compares v115's move with the proposed follow-up. In each sample v115 continues both lines through two further turns. A decision keeps the original plan only if mean gain reaches 0.024 and neither difference falls below −0.01. Fewer than two valid pairs in four attempts count as unavailable. The script saves predictions before scoring the outcome of each change with v115 completing the game. Decisions within a game can reverse earlier gains. This diagnostic measures individual choices on a development trace and cannot establish the win rate of a revised policy.

The 19 comparisons across 14 development games recommended reverting 12 follow-ups, keeping six and left one unresolved. The 12 proposed reversions included three moves that cost a win, one that saved a win and eight that left the winner unchanged when v115 resumed. The six retained moves and the unresolved move left the result unchanged. A loss and a rescue occurred on the same trajectory at prompts 151 and 202. Dropping the earlier move could remove the later opportunity entirely. No full-match gain is claimed.

```sh
python3 -B "$src/jepa_intent_trace.py" "$run" "$run/intent-coverage"
python3 -B "$src/jepa_intent_recheck.py" "$run" "$run/intent-recheck"
```

Use [terminal review](jepa_endings.py) with `--endings --segments --condition --watch` and the resources, initiative or guide profile. For up to seven close decisions it pairs the teacher and a rival in a fresh sampled world, then lets v115 finish both games. It skips pending continuations and moves with strong short-term evidence. The native `endings` operation accepts only a teacher-first pair of distinct legal choices on a conditioned fork. Each side gets up to 32 turns with a separate 160-callback limit per turn. If either game fails or reaches the limit without a result, neither side earns a label.

The pilot requires at least three completed pairs. It stops after three identical outcomes across the alternatives, a margin of two wins, or five complete pairs. Draws contribute zero wins. A tie preserves the original planner's decision. The audit checks sampling salts, turn bounds, winners, scores, the original comparison and any resulting veto or intervention. The simulated outcomes never replace the result of a real benchmark game.

Terminal review won 61 of 96 development games. On the same deals it gained two wins and lost eight compared with the historical resources player with resolution checkpoints (67 wins). The native builds differ, so this comparison describes the two complete players. The result gives no reason to enable terminal review in the browser.

The `tactics` profile considers a wider range of cast and activation choices and checks a sampled reply before accepting an immediate priority change. `consensus` adds an independent sample for close priority and combat choices. `recovery` tests two or three additional turns in up to six close positions per game. `patience` lets the player pass on an interactive spell in a main phase, then checks whether the advantage persists for another two turns. All four use conditioned samples. The two-choice `tempo` variant uses `--width 4` and tests each plan against a single immediate action. `priority` reserves the last quarter of the budget for activations, targets and optional triggers.

`pressure` scales the intervention margin with v115's estimated chance of winning. `--segments` lets the actor restart a simulation after a spell or ability resolves. The optional engine cursor carries the priority tracker and preserves rollback on an unanswered prompt. It stops only after resolution, outside a pending payment or cancellation, before generating the next priority menu. The [replay check](jepa_segments.py) compares both seats' observations and v115 choices to the archived development games.

With `--formation`, the [combat planner](formation.rs) compares v115's declaration with single changes and coordinated attacks or blocks. The engine validates the resulting group. The [selector](jepa_combat.py) requires the entire visible sequence and its choices to agree across independent samples. It checks every prompt again as the real declaration proceeds and discards any remaining steps on a mismatch. The `strategy` profile combines these plans with longer forecasts in close positions.

`follow` considers a longer horizon in up to twelve close positions and defers to v115 through the evaluated turn boundary after choosing a deeper alternative. `durable` instead reviews short-term priority changes by sampling longer replies. Its score weights the immediate estimate at 40% and later estimates at 60%. The [prefix replay](jepa_prefix.py) accepts `--extended` to check the effect of every deep override, including changes in games where the winner ultimately stayed the same. An engine error on either side of a replay gives no decision-level win label.

`resources` reviews changes to land plays, activated abilities and optional effects. On other priority choices it uses the tactical reply check. After a successful deeper override it follows v115 through the evaluated boundary, except when playing a land makes new actions immediately relevant. `settle` applies follow-through to two-choice plans. `distribution` uses up to four paired samples when two draws disagree and discounts actions that lose value in some draws.

The `sequence` profile adds up to three actions to the guide search during the player's own main phase when the stack is empty. These can include casting before playing a land or activating a permanent before spending mana on a spell. A changed turn, opponent's action or different visible continuation invalidates a queued follow-up.

The `route` profile delegates lands, activations on an empty stack, optional effects and proactive main-phase casts to the resources policy. It uses guide for combat, targets, responses and other choices. Both policies share the game budget and honor any pending continuation from the other. The route uses only the acting seat's view and v115's proposed move.

The [relay search](relay.rs) can look past stack resolutions and opposing decisions to evaluate a second action later on the same turn. It checks both the teacher's first action and alternative lines. It searches at most six proactive decisions in the first ten turns. For a plan to remain valid, the complete sequence of the acting player's intervening menus must match across both simulations and the live duel. Opposing menus stay private.

The `interrupt` profile checks activated abilities when v115 would pass. It adds the opponent's upkeep, the last window before attackers or blockers, and responses to the opposing stack. It looks through the following turn for these choices and spends at most 16 searches on the added windows.

`initiative` changes the required gain by move category. It favors attacks and ability use, and asks for stronger forecasts before holding spells or changing lands. `counterplay` keeps the original guide threshold. When a short forecast prefers the teacher, it can look another two or three turns ahead for opportunities such as using an ability, attacking, changing targets or choosing a different spell mode.

[Trajectory review](jepa_horizon.py) revisits up to eight close choices per game. It uses both original sampled hands to compare each decision again two turns later. This isolates the extra time from the variability of drawing a new hand. A delayed improvement must survive in both samples. Each report stores the original and final choices and the common random seeds.

[Outlook](jepa_outlook.py) gives the resources player a second opportunity when it declines to change a move and estimates the teacher's win probability at 58% or less. It compares two choices over five more turns on up to six fresh sampled hands. At least four paired results are required. An improvement must persist after dropping the best draw and the average gain must exceed both 0.042 and 0.85 standard errors. At most one decision per turn and six decisions per game receive this search.

The [reserve player](jepa_reserve.py) tests whether to leave mana open for interaction. After the guide accepts a voluntary main-phase cast, it checks for an instant or flash card in hand with a plausible cost. The [native forecast](reserve.rs) compares casting now with passing on proactive casts in this turn's main phases. Both trials must agree on the later passes and favor waiting. The player checks the visible observation and legal moves again before executing each pass. A changed menu cancels the rest of the plan. Scores on the subsequent passes refer to the complete plan. The auditor verifies their link to the original trial.

The `timing` profile compares proactive casts of reactive instants against holding them for attacks, blocks and responses to a spell. It can play a land or another available spell instead of passing. The simulated and live policies filter the same names from the acting hand. After two sampled games agree on the follow-up choices and favor holding, the player checks each later menu and stops the plan on a mismatch. It resumes the resources search as soon as the plan is complete.

[Successive elimination](jepa_tournament.py) compares all candidate actions to v115 using the same two samples. The best two alternatives receive two more samples. The leading alternative can receive another two. The forecast runs through three or four turns and scores the acting player's view or the actual result if play has ended. The auditor checks that eliminated choices never reappear, the chosen move was tested in every round and one lucky draw cannot explain the whole advantage.

[Beam search](jepa_beam.py) proposes up to three layers of choices on one simulated turn. Up to two different opening moves can be extended at each layer. Only the acting player's menus are used. Each finalist competes against the original teacher on two additional samples, which must reproduce all the intervening observations. The live player cancels the rest of a line on the first mismatch. An accepted plan and any later changes it triggers share the evidence for the entire sequence.

## Which decisions beat the teacher?

The [failed simulation replay](jepa_missed.py) checks how much the search misses when every attempt to simulate a decision fails. Run `python3 -B "$src/jepa_missed.py" "$run"` on the completed `resources-segments` development run. For each such decision, replay the earlier overrides and check the acting seat, observation, turn, prompt and v115 action against the original actor. Play each candidate once, including v115's choice, then give both players to v115. This excludes later overrides that could obscure the effect of the move. A replay error on either side leaves the comparison unresolved.

Of 2,981 searches on 96 games, 149 had no successful sample. Those searches had 395 alternatives. The [archive check](jepa_missed_audit.py) verifies all 544 branch endpoints against the requested moves and observations and reconstructs the result of every comparison. Run `python3 -B "$src/jepa_missed_audit.py" "$run"` after the replay. Both branches use v115 after the intervention. The actual search player can still make additional changes later.

Against that v115 continuation, 13 alternatives recovered a loss across eight decisions, six games and five deals. Another 34 gave up a win across 16 decisions and ten games. One comparison was unavailable. In 11 of 44 decisions where v115 would lose if left in charge, the archived player went on to win. Each decision can have several alternatives and a single game can contain several such decisions.

Of the 28 games the segmented resources player actually lost, 16 had a failed search. Among 75 alternatives in those games, three turned a losing continuation into a win. Two were consecutive Brainstorm choices with an invalidated prefix on deal 37. The third was an optional action on deal 34 whose simulation exceeded the work limit. These are two distinct games identified with hindsight. This diagnostic supplies no live decisions or training labels.

The [missed move replay](jepa_reach.py) changes one choice on a development reference and lets the archived teacher finish. It selects only seats lost by both the original teacher and the resources player with resolution checkpoints. It samples up to 32 different plays from the first 14 turns of each deal, stratifying by action category. The `searched` column indicates membership in the usual flexible candidate list. It does not indicate that search actually reached that observation. An unsuccessful replay cannot rule out other paths or a sequence that requires multiple changes.

The optional [early development search](jepa_develop.py) checks up to ten more voluntary decisions on the player's first four turns. It can try casting before a land, saving a spell or activating an ability at upkeep. A matching algorithm assigns colored pips to individual mana sources. The small score adjustment reflects which spells remain payable now, after untapping and with a land in hand. This is a heuristic based on card text. The engine still determines all legal moves. Two out of three samples must show an improvement of at least one percentage point and the mean must clear the policy's threshold.

With `--value imminent`, the recurrent model flags a possible near-term change in the winner. The engine simulates the same sample two turns further before scoring it with the original position evaluator. The flag can change the amount of search at up to ten decisions per game.

[Intervention replay](jepa_forks.py) identifies a change by its deal, seat and complete sequence of prior overrides. If several policies played exactly the same sequence, the report counts it once. For each change, v115 finishes the game twice, once following the previous sequence and once after adding this decision. A completed game with that exact sequence already provides the corresponding result. Missing endpoints are replayed with the original actor. An error on either side leaves the effect unresolved. The tool rejects conflicting terminal results and any source outside the development panel. It reports the first listed player's predicted gain for shared decisions. These comparisons measure changes in the winner on the realized deal. They do not establish the move's expected value on unseen draws.

After completing two or more development runs, use `python3 -B "$src/jepa_forks.py" "$run" "$run/forks" resources follow` with the desired list of players. Use a separate output directory when changing the list. This analysis never supplies the live player with outcomes or future cards.

Use `python3 -B "$src/jepa_fork_report.py" "$run/dev" "$run/forks"` to group interventions by action. The reported net is the number of gains minus harms divided by the number of resolved interventions. The intervals resample all branches of a deal together. Many families are compared and all moves were selected by experimental players. Treat the intervals as descriptive.

[The learned gate](jepa_gate.py) estimates whether a proposed change helps conditional on it changing the outcome. Its regularized logistic model sees forecast gains, disagreement, timing and broad action categories. All paths and both seats of a deal stay in the same fold for out-of-fold predictions. Use `python3 -B "$src/jepa_gate.py" "$run" "$run/forks"` with the full development replay collection, then `--profile route --gate` for validation. The final weights use all development deals. Only a new game panel can measure the effect of the gate, since rejecting an early decision changes the later choices.

## Reproduce

Use a prepared v125 archive with the original native actor, v115.json, names.json, texts.json, teacher shards 0000 through 0191, the pinned encoder sources and the deck files used by [the sampled world experiments](JEPA-worlds.md). Run the following in that archive with the cantrip source directory in `src`, an absolute experiment directory in `run` and the IronSmith release directory in `release`. Use separate output directories for different configurations. The manifests reject changes to the model, actor or schedule when resuming.

```sh
export PYTHONPATH="$src${PYTHONPATH:+:$PYTHONPATH}"
mkdir -p "$run"
python3 -B "$src/build.py" --verify-only
python3 -B "$src/build.py" --release "$release" --actor-output "$run/actor-public"
cp "$run/actor-public" "$run/actor-dual"
cp "$run/actor-public" "$run/actor-joint"
cp "$run/actor-public" "$run/actor-segments"
cp "$run/actor-public" "$run/actor-formation"
cp "$run/actor-public" "$run/actor-reserve"
cp "$run/actor-public" "$run/actor-timing"
cp "$run/actor-public" "$run/actor-relay"
cp "$run/actor-public" "$run/actor-beam"
cp "$run/actor-public" "$run/actor-boundary"
cp "$run/actor-public" "$run/actor-rounds"
cp "$run/actor-public" "$run/actor-endings"
cp "$run/actor-public" "$run/actor-cards"
python3 -B "$src/jepa_campaign.py" development "$run/dev"
python3 -B "$src/jepa_campaign.py" validation "$run/validation"
python3 -B "$src/jepa_campaign.py" confirm "$run/confirm" --schedule-only
python3 -B "$src/jepa_campaign.py" confirm2 "$run/confirm2" --schedule-only
python3 -B "$src/jepa_position.py" "$run"
python3 -B "$src/jepa_dual.py" "$run"
python3 -B "$src/jepa_race.py" "$run"
python3 -B "$src/jepa_table.py" "$run"
python3 -B "$src/jepa_boundaries.py" "$run" --workers 7 --repeats 4
python3 -B "$src/jepa_rollforward.py" "$run"
python3 -B "$src/jepa_posterior.py" "$run"
export JEPA_ROLLER="$run/actor-public" JEPA_CAMPAIGN="$run/actor-rounds"
export JEPA_ENDINGS="$run/actor-endings"
export JEPA_SEGMENTS="$run/actor-segments"
export JEPA_RESERVE="$run/actor-reserve"
export JEPA_TIMING="$run/actor-timing"
export JEPA_BEAM="$run/actor-beam"
export JEPA_ROUNDS="$run/actor-rounds"
export JEPA_RELAY="$run/actor-relay"
python3 -B -m unittest test_jepa_campaign test_jepa_adaptive test_jepa_worlds test_jepa_advantage test_jepa_v125 test_jepa
python3 -B "$src/jepa_segments.py" "$run"
python3 -B "$src/jepa_match.py" "$run" "$run/dev-tempo" --watch --condition --profile tempo --budget 48 --first 1 --margin .029
python3 -B "$src/jepa_prefix.py" "$run/dev" "$run/dev-tempo"
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/dev-tempo" --verify-all
python3 -B "$src/jepa_match.py" "$run" "$run/tactics" --watch --condition --profile tactics --budget 48 --first 1 --margin .029
python3 -B "$src/jepa_match.py" "$run" "$run/guide" --split validation --watch --condition --profile guide --width 3 --value mix --budget 48 --first 1 --margin .032
python3 -B "$src/jepa_match.py" "$run" "$run/guide-long" --split validation --watch --condition --profile guide --width 3 --value mix --budget 144 --first 1 --margin .032
python3 -B "$src/jepa_match.py" "$run" "$run/sequence" --watch --segments --condition --profile sequence --value mix --width 3 --budget 96 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/route" --watch --segments --condition --profile route --value mix --width 3 --budget 80 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/supported" --watch --segments --condition --profile route --value mix --width 3 --budget 80 --first 1 --margin .032 --minimum .05 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/relay" --watch --segments --condition --profile relay --value both --width 3 --budget 64 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/interrupt" --watch --segments --condition --profile interrupt --value mix --width 3 --budget 96 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/initiative" --watch --segments --condition --profile initiative --value mix --width 3 --budget 96 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/counterplay" --watch --segments --condition --profile counterplay --value mix --width 3 --budget 96 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/trajectory" --watch --segments --condition --profile trajectory --value mix --width 3 --budget 96 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/bounded-check" --split validation --watch --segments --condition --profile guide --value mix --width 3 --budget 144 --first 1 --margin .032
python3 -B "$src/jepa_match.py" "$run" "$run/reserve" --watch --segments --condition --profile reserve --value mix --width 3 --budget 96 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/table-control" --watch --segments --condition --profile guide --value mix --width 3 --budget 96 --first 1 --margin .032 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/table" --watch --segments --condition --profile guide --value table --width 3 --budget 96 --first 1 --margin .032 --memo
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/table" --versus "$run/table-control"
python3 -B "$src/jepa_match.py" "$run" "$run/recovery" --watch --condition --profile recovery --budget 48 --first 1 --margin .029
python3 -B "$src/jepa_prefix.py" "$run/dev" "$run/recovery" --extended
python3 -B "$src/jepa_match.py" "$run" "$run/follow" --watch --condition --profile follow --budget 64 --first 1 --margin .029
python3 -B "$src/jepa_match.py" "$run" "$run/resources" --watch --condition --profile resources --budget 64 --first 1 --margin .029
python3 -B "$src/jepa_match.py" "$run" "$run/outlook" --watch --segments --condition --profile outlook --budget 64 --first 1 --margin .029 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/timing" --watch --segments --condition --profile timing --budget 64 --first 1 --margin .029 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/tournament" --watch --segments --condition --profile tournament --value mix --budget 52 --first 1 --margin .025 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/beam" --watch --segments --condition --profile beam --budget 64 --first 1 --margin .029 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/round-jepa" --watch --segments --condition --profile resources --value round-jepa --budget 64 --first 1 --margin .029 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/round-control" --watch --segments --condition --profile resources --value round-control --budget 64 --first 1 --margin .029 --memo
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/round-jepa" --versus "$run/round-control"
python3 -B "$src/jepa_match.py" "$run" "$run/imminent" --watch --segments --condition --profile resources --value imminent --budget 64 --first 1 --margin .029 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/develop" --watch --segments --condition --profile resources --develop --budget 64 --first 1 --margin .029 --memo
python3 -B "$src/jepa_match.py" "$run" "$run/develop-check" --split validation --watch --segments --condition --profile initiative --develop --value mix --width 3 --budget 96 --first 1 --margin .032
python3 -B "$src/jepa_campaign_report.py" "$run/dev" "$run/resources" --verify-all
python3 -B "$src/jepa_match.py" "$run" "$run/resources-check" --split validation --watch --condition --profile resources --budget 64 --first 1 --margin .029
python3 -B "$src/jepa_match.py" "$run" "$run/dual" --watch --condition --profile tactics --budget 48 --first 1 --margin .029 --value dual
python3 -B "$src/jepa_match.py" "$run" "$run/strategy" --watch --segments --formation --condition --profile strategy --width 3 --budget 64 --first 1 --margin .029 --value mix --verify-results
```

For validation change the destination and pass `--split validation`. Select a single completed player. For the historical guide run, `$run/v6` holds the original Python player and `$run/actor-guide` is its native executable. When validating a new build, supply the exact source directory and actor used for that run. The [auditor](jepa_campaign_report.py) independently reconstructs the score, checks the recorded interventions and reports results by seat and format.

```sh
python3 -B "$src/jepa_campaign_report.py" "$run/validation" "$run/guide-long"
python3 -B "$src/jepa_confirm.py" "$run" "$run/guide-long" "$run/v6" "$run/actor-guide" "$run/confirm-guide-long" --workers 7
```

The historical experiments used different actor builds as the sampling and streaming code evolved. Their settings pin those binary and model hashes. Rebuilding the current source runs the latest version of each search policy. Exact historical binary hashes depend on the toolchain and build flags.
