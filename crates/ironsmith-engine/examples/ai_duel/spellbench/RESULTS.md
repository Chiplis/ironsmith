# IronSmith Ace match results

**Ace solves more of the tested combat positions. The full games do not establish a reliable advantage over Guide Long.** The separate mtg-kernel adapter won its local series against each of seven opponents. No results are pooled across engines or revisions.

The [Basilisk comparison](ENSEMBLE.md#ironsmith-benchmark) uses both
full networks within IronSmith against Guide Long and the current Ace.

## Play policy against Guide Long

Both seats use IronSmith's native duel loop, a shared v115 checkpoint, and independent search controllers. Each deal is played twice with the controllers swapped. The native benchmarks used the worktree's AI sources with cached native engine dependencies. Browser tests check execution and reset behavior separately.

| Search version | Games scored | Wins | Losses | Score | Paired 95% interval | Pairs won / tied / lost |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [Before the combat tie-break](iron.tsv) | 124 | 65 | 59 | 52.4% | 46.8–58.1% | 8 / 49 / 5 |
| [Current Ace on fresh deals](fresh.tsv) | 32 | 16 | 16 | 50.0% | 37.5–62.5% | 2 / 12 / 2 |

The first run covered every ordered matchup starting at seed 4862000. It allowed 450 seconds per pair, then 810 seconds per timed-out game. Of 26 retries, 24 finished. Two pairs were excluded. Seed 4862050 (Spy against CawGates) failed when the engine could no longer pay a planned mana cost. The other game on that deal timed out and the pair was dropped. Both games on seed 4862052 (Wildfire mirror) timed out again. The two-sided sign test gives p = 0.58.

The final version prioritizes a winning all-out attack even when the predicted margin is small. The follow-up chose a fresh 16-pair schedule where each deck appears four times, before seeing its results. It allowed 1,500 seconds per pair. Both timed-out games finished on the same deals with a 1,800-second individual allowance. There were no exclusions. Ace averaged 289 scored branches per game against Guide Long's 197. Both have a 144-probe budget. The additional simulations are a cost to consider before making Ace the default.

To repeat the follow-up, use the variables in the [setup instructions](README.md) and a new output directory. Append `--retry-timeouts 1800` to the first command for any timeouts.

```sh
python3 "$LAB/duels.py" "$RUN/fresh" --binary "$DUEL" --pool "$RUN/pool.json" --v115 "$RUN/v115.json" --opponents guide-long --first 9206220 --limit 16 --timeout 750 --workers 4
python3 "$LAB/duels.py" "$RUN/fresh" --export "$RUN/fresh.tsv"
```

## Combat checks

During development four positions exposed a missed finish. Both bots also played a separate seeded sweep with one to four blockers, two to five extra attackers, and six random boards per combination. Life was set to the sum of the smallest unblocked powers. All creatures were ordinary attackers or blockers with no tricks. Only sending the full team guarantees lethal through optimal blocks.

Ace found **96 of 96** attacks and Guide Long found **92 of 96**. All four misses had four blockers. This narrow test measures recognition of lethal damage. It does not measure over-attacking in nonlethal positions, interactive spells or overall win rate.

```sh
cargo test --profile test-fast -p ironsmith-duel-ai --test guide_long paired_combat_sweep -- --ignored --nocapture
```

## Separate experiment in mtg-kernel

These games evaluate the **sparring adapter**. It uses Basilisk 4 and 3 for move proposals, the kernel's hidden-state sampler, a blended position estimate and Ace's paired comparison rule. The Play opponent uses v115 and Guide Long in IronSmith. The engines have different action menus, search depths and rules implementations. The external bots never played directly against the Play opponent.

The [first rotation](field.tsv) covered 128 games per opponent with no errors or draws. The adapter won 689 of 896 games. Each row below uses the same 64 deals starting at seed 4862000.

| Local opponent | Wins | Losses | Score |
| --- | ---: | ---: | ---: |
| Basilisk 3 | 68 | 60 | 53.1% |
| Basilisk 4 | 73 | 55 | 57.0% |
| Basilisk 2 (chains-a) | 83 | 45 | 64.8% |
| Basilisk 1, highest-probability action | 102 | 26 | 79.7% |
| Basilisk 1, sampled | 111 | 17 | 86.7% |
| Heuristic | 124 | 4 | 96.9% |
| Uniform | 128 | 0 | 100% |

On three [fresh rotations](confirmation.tsv) beginning at seed 5964000, the unchanged adapter again scored above 50% against both of the strongest policies. All 768 games finished.

| Opponent | Wins | Losses | Score | Paired 95% interval | Two-sided sign test |
| --- | ---: | ---: | ---: | ---: | ---: |
| Basilisk 3 | 231 | 153 | 60.2% | 56.5–63.8% | p < 0.000001 |
| Basilisk 4 | 210 | 174 | 54.7% | 51.3–58.1% | p = 0.0096 |

The four learned policies come from the [public player](https://github.com/jackmaiorino/spellbench/releases/tag/play-v1.2.1). Heuristic and uniform are local baselines. The [rated snapshot](https://github.com/jackmaiorino/spellbench/blob/ce322650d6fcb8dfa0ae44c7138c7d6cbcfaea70/benchmarks/pauper-ladder-v3/snapshots/2026-11-26/LEADERBOARD.md) uses its own engine bridge, bot launchers, timings and validity checks. We did not run its B1 search entrant, g115, c12 or gorge-ar8. These results establish no official rating or sweep of the ladder.

## Training checks

The 512 Basilisk 3 outcome games supplied 6,336 training positions across 448 games and 855 validation positions across the last 64 games. The fitted evaluator's mean squared probability error on validation was 0.146. A constant 50% prediction gives 0.250 on decisive outcomes. A separate 1,024 games supplied 278 card and timing preferences. A four-teacher fit improved the alternate kernel validation score slightly but scored worse on the spectator positions, so Play uses the spectator fit.

## Reading the logs

Run `python3 duels.py field.tsv` from this directory to check any table by substituting its filename. The first three columns give the seed and the decks at seats zero and one. Indices 0–7 denote Wildfire, Rally, Affinity, Elves, Spy, Burn, CawGates and Faeries. Each two-character result records the winning seat first with Ace in seat zero, then with Ace in seat one. Thus `01` wins twice, `10` loses twice and `00` or `11` splits. A draw is `D`, timeout is `T`, other failure is `E` and an absent pair is `--`. A failure excludes the whole pair.

Intervals use 4,000 bootstrap resamples of deals, preserving both games. The exact two-sided sign test compares the number of pairs won and lost on points, omitting tied pairs. Tests are per opponent without a multiple-comparison correction. A small sample or a high failure rate can make a result misleading.
