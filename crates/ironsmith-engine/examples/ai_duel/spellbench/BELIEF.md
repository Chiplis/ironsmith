# Belief search with a learned action value

The experimental native player shares the [UI policy](../../../../ironsmith-duel-ai/README.md)
and keeps its lethal search, tactical rules and fallback behavior. The browser
default is unchanged. This experiment combines ideas from
[Learned Belief Search](https://arxiv.org/abs/2106.09086) and
[DouZero](https://arxiv.org/abs/2106.06135). It uses a smaller, restricted
action space and a pre-trained prior. Turnseer's
[public description](https://www.reddit.com/r/reinforcementlearning/comments/1yw1p9k/we_trained_selfplay_rl_agents_to_play_magic_the/)
motivated testing short rollouts over multiple worlds.

## Results against the UI policy

| Panel | W–L | Score | Paired 95% interval | Swept / split / lost | Probes / paired worlds / overrides |
| --- | --- | --- | --- | --- | --- |
| [Creature lists, new deals](belief-creatures.tsv) | 67–61 | 52.3% | 47.7–57.0% | 6 / 55 / 3 | 44 / 264 / 3 |
| [Pauper after retries](belief-pauper.tsv) | 65–59 | 52.4% | 47.6–57.3% | 6 / 53 / 3 | 257 / 1494 / 24 |
| Combined | 132–120 | 52.4% | 49.2–55.6% | 12 / 108 / 6 | 301 / 1758 / 27 |

Keep the UI default. The pooled paired sign test gives p = 0.238.
The challenger won 132 of 256 scheduled games (51.6%) counting missing
games as nonwins. Urzatron against itself and Grixis Affinity against
Urzatron exceeded the extended time limit. They account for all four
missing games. The Pauper lists were held out from this action fit,
though earlier components may have seen them.

The new comparison ran in 24 creature games and 82 Pauper games.
An override means the search changed the ensemble recommendation.
Later tactical checks can still change the final action. Incomplete
probes retain the original move. For a follow-up, compare the learned
sampler alone against the same sampler with the action network enabled
on fresh deals, and extend proposal coverage beyond Basilisk menus.

## Training

[Self-play](belief.py) uses eight creature and burn lists. First play two
rounds of all 64 ordered deck pairs using Basilisk with its search disabled.
On supported cast and combat menus, sample a plausible move on 10% of
exploration draws. A plausible move has a logit less than 3.5 below the
maximum. Exploration is deterministic given the player's visible position.

Fit a 272 → 32 → 1 ReLU network with sigmoid output to the terminal win
indicator of the player who made each recorded choice. Inputs are 224
actor-relative position features and 48 legal action features from the
existing move reader. Ignore draws, errors and forced moves. The second
generation plays one more round with the same exploration rule, choosing
the highest predicted win probability among plausible actions otherwise.
Fit the final model from scratch on the combined data. Each fit uses 12
epochs of mean squared error with AdamW and a fixed CPU seed. Rust checks
a PyTorch prediction when loading each model.

## Playing

On up to four eligible decisions per game, the [challenger](../cantrip/belief.rs)
compares the highest-scoring plausible alternative to the ensemble's preferred
move. The [retention prior](RETENTION.md) weights unseen cards without
replacement using public context and the original decklists. Known cards
stay fixed. Both moves receive the same sampled hand, libraries and seed.
The direct pilot continues each line through the rest of this turn and the
next, using the existing tactical hooks. Terminal outcomes take precedence
over the Guide and Ace estimate. Failed sampling or replay keeps the
ensemble move.

The search subtracts the average downside from the average gain, then
counts the model's predicted difference clipped to ±0.1 as one additional
sample. A change requires positive simulated evidence and a combined
gain of at least 0.024. The learned hand prior also applies to the
challenger's remaining ordinary searches. The benchmark measures the
combined change. It cannot attribute a win to a specific component.

## Reproduce

Use a fresh output directory, the repository's cards.json, Python 3.11+,
NumPy and CPU PyTorch. From the repository root run

```sh
P=crates/ironsmith-engine/examples/ai_duel/spellbench
W=target/belief
CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=32 CARGO_PROFILE_RELEASE_OPT_LEVEL=2 CARGO_PROFILE_RELEASE_INCREMENTAL=true cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
python3 -B "$P/belief.py" "$W" prepare
python3 -B "$P/belief.py" "$W" train --rounds 2
python3 -B "$P/belief.py" "$W" bootstrap
python3 -B "$P/belief.py" "$W" update
python3 -B "$P/belief.py" "$W" fit
python3 -B "$P/belief.py" "$W" arena
python3 -B "$P/belief.py" "$W" arena --pool pauper
python3 -B "$P/belief_report.py" "$W"/arena-*.jsonl
(cd "$P" && python3 -B -m unittest test_belief test_self_play)
```

The arena uses the shared native IronSmith controller with London mulligans,
the reconstructed v115 pilot, diverse-deep.bin, diverse-reader.bin,
card-value-tuned.json and manual flag 4 on both sides. The native arena's
unmodified default weights are older. These games measure the UI policy
in the Rust runner. They do not measure browser latency or WASM behavior.
Both games of a deal use the same starting player, decks and seed while
the challenger switches seats. The 95% percentile interval resamples
whole deals 20,000 times. The two-sided binomial test counts sweeps
versus swept deals. Both statistics exclude incomplete pairs.

To skip training after `prepare`, restore the [frozen model](belief-action.json.gz)
with `gzip -dc "$P/belief-action.json.gz" > "$W/q.json"` and run the two
arena commands. Its uncompressed SHA-256 is
`f2b6f121aed6eade30d00274caaa3a492ee8d3baab1e3ae82dbf71c0e1f16afd`.
Use `--worlds 24` in a fresh run directory to increase the per-decision
sample count from six to 24.

Both self-play rounds completed without errors. They generated 7,263 and
3,839 examples. Basilisk scored 1,579 of the 11,102 recorded menus.
The other examples came from the direct pilot. Consequently the distribution
of actions is heavily influenced by the starting policy, and the learned
action model only intervenes on a subset of decisions at evaluation.

## Local self-play throughput

The [native collector](../self_play.rs) runs one process per generation,
compiles the deck pool in parallel and keeps the networks resident.
It uses Rayon workers, a native example-wide mimalloc allocator and a
[training callback](../cantrip/belief.rs) that only records chosen
actions. Training has no search, so it needs no cloned search checkpoint.
Every game still uses the full rules engine, the same London mulligans
and the same turn limit. The collector writes up to 256 games at a time in
schedule order. Python checks every seed and pair before publishing the
file. Fitting reads one game at a time into contiguous float32 buffers.

On this eight-CPU Mac, the following wall times include Python startup,
the native process, card compilation, game simulation and writing the
training JSONL. The new runner also validates its output. Timings exclude
Rust compilation, assembling the card pool and PyTorch fitting. Each
row is one run. All games finished with winners.

| Collector | Phase | Workers | Games | Seconds | Games/s |
| --- | --- | ---: | ---: | ---: | ---: |
| Original executable, one process per game | train | 5 | 128 | 30.793 | 4.16 |
| Native | train | 5 | 128 | 6.270 | 20.41 |
| Native | train | 8 | 128 | 5.954 | 21.50 |
| Native | train | 5 | 512 | 21.967 | 23.31 |
| Native | train | 6 | 512 | 22.845 | 22.41 |
| Native | train | 8 | 512 | 20.582 | 24.88 |
| Native | train | 8 | 1,024 | 42.387 | 24.16 |
| Native | update | 8 | 1,024 | 40.695 | 25.16 |

The original 1.88 games/s estimate came from file timestamps on a
different run. The matched 128-game measurement above gives a 4.9×
speedup at five workers. Across the original 192 deals both phases
matched every winner, coverage count and chosen feature vector.
Both newly fitted checkpoints matched the originals byte for byte.
The 512-game outputs at five, six and eight workers were identical
after removing elapsed times.

Use fresh prepared directories for each run. For example, after building
as above, run the following at the repository root.

```sh
P=crates/ironsmith-engine/examples/ai_duel/spellbench
W=$(mktemp -d)
python3 -B "$P/belief.py" "$W" prepare
time python3 -B "$P/belief.py" "$W" train --workers 8 --rounds 16
```

For the earlier collection strategy add `--legacy`. To reproduce the
original allocator as well, pass the path to a pre-change build with
`--binary`. Training defaults to the available CPU count capped at eight.
The arena keeps its five-worker default. The native timeout covers the
whole batch at the configured allowance per game multiplied by the game
count. The original process-per-game collector retains individual timeouts.

At 25 games/s a 250-million-game collection would take roughly 116 days
at sustained throughput, before fitting. The 100 games/s goal needs
another fourfold improvement. Profiling showed the engine spending
substantial time resolving priority windows and rebuilding continuous
effects, including copying calculated characteristics. Even after
initialization, the 1,024-game update took 38.3 seconds. Reducing output
or startup costs alone cannot close the gap. The fitter still holds the
entire training tensor in memory, so very large runs need sharding.

## Pair time limits

The [first Pauper pass](belief-pauper-initial.tsv) produced 58 wins and
54 losses on complete pairs. Eight pairs hit the 180-second timeout,
all with Urzatron. A timeout discards both seats even if the first
finished. Repeat all timed-out pairs with the original model and seeds
and a 600-second pair limit using

```sh
python3 -B "$P/belief.py" "$W" arena --pool pauper --retry --timeout 600 --workers 3
python3 -B "$P/belief_report.py" "$W/arena-pauper.retry.jsonl"
```

The measured retries started during the first pass with `--follow`.
Contention, machine speed and time limits can affect which pairs finish.
