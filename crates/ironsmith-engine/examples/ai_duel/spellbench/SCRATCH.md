# Scratch self-play in native duels

## Research choice

The [Turnseer announcement by the developers](https://www.reddit.com/r/MachineLearning/comments/1yw1y8u/turnseer_achieving_superhuman_performance_in/) describes self-play, generalist agents and matchup statistics from millions of games. I could not independently confirm 250 million training games, their optimizer or network design. The [linked article](https://subversion.ai/blog/turnseer) was inaccessible during the audit. No result here depends on their reported performance.

[AlphaZero](https://arxiv.org/abs/1712.01815) improves a policy through search with known dynamics. [MuZero](https://arxiv.org/abs/1911.08265) learns planning dynamics. IronSmith already has rules and legal menus. Neither method by itself solves hidden hands. Searching the true state would leak information. [Learned Belief Search](https://arxiv.org/abs/2106.09086) offers a route to sampling plausible worlds, while [ReBeL](https://arxiv.org/abs/2007.13544) explicitly tracks public beliefs. Both would add substantial inference cost before the first learning test. [Deep CFR](https://arxiv.org/abs/1811.00164) requires counterfactual traversals that are expensive on long native duels. [DouZero](https://arxiv.org/abs/2106.06135) motivates representing candidate actions directly and learning from completed games.

Use [clipped PPO](https://arxiv.org/abs/1707.06347) and [GAE](https://arxiv.org/abs/1506.02438) on each seat's own sequence. Gamma is one. Lambda starts at 0.98 to retain more early signal. Rewards are +1, 0 or −1 at termination. Failed games receive no update. Training against frozen snapshots borrows opponent diversity from [NFSP](https://arxiv.org/abs/1603.01121) and [PSRO](https://arxiv.org/abs/1711.00832). This is a fixed mixture, with no equilibrium solver, average-strategy fit or convergence guarantee.

## Reproduction

Run from the repository root. Use a new directory for a fresh experiment. The isolated build can take considerable time. Keep the initial and historical snapshots with the run. Move PAUSE aside only when intentionally resuming.

```sh
P=crates/ironsmith-engine/examples/ai_duel/spellbench
W=target/scratch-selfplay-v1
R=$W/run01
PY=$W/env/bin/python
mkdir -p "$W"
uv venv --python 3.12 "$W/env"
uv pip install --python "$PY" torch==2.15.0 numpy==2.6.0
CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=32 \
CARGO_PROFILE_RELEASE_OPT_LEVEL=2 CARGO_PROFILE_RELEASE_INCREMENTAL=true \
nice -n 10 cargo build -j2 --target-dir "$W/native" --release --locked \
  -p ironsmith-engine --features compiler-bridge --example ai_duel
cp "$W/native/release/examples/ai_duel" "$W/actor"
"$PY" -B "$P/test_scratch.py"
"$PY" -B "$P/scratch.py" start "$R"
"$PY" -Bu "$P/scratch.py" eval "$R" --checkpoint 0 --opponent random --count 128
"$PY" -Bu "$P/scratch.py" eval "$R" --checkpoint 0 --opponent ui --count 64
nice -n 10 "$PY" -Bu "$P/scratch.py" train "$R" --device mps --limit 1000
touch "$R/PAUSE"
mv "$R/PAUSE" "$R/PAUSE.previous"
nice -n 10 "$PY" -Bu "$P/scratch.py" train "$R" --device mps --limit 1000
"$PY" -Bu "$P/scratch.py" eval "$R" --checkpoint 1000 --opponent 0 --count 128
"$PY" -Bu "$P/scratch.py" eval "$R" --checkpoint 1000 --opponent random --count 128
"$PY" -B "$P/scratch.py" report "$R"
"$PY" -B "$P/compare_transformer.py" "$R/dev/0-random-128/raw.jsonl" "$R/dev/1000-random-128/raw.jsonl"
```

Training stops at the next review milestone even if the limit is higher. On resume set the limit to the next desired milestone. The history and HTML report are refreshed after each completed update. Training randomness uses a saved NumPy generator and deterministic per-deal action streams. Device kernels and concurrent inference batching may introduce numerical differences. Do not mix model configurations. The paired bootstrap resamples deals, with a draw worth zero for win rate. The final seed family is reserved for 100k. A failed subprocess leaves its schedule for investigation.

The flat menu includes all supported actions. Token lengths round up in multiples of eight. Links gather referenced public or own-hand card features directly. History retains the last six decisions of that player. Card names are learned within the panel. Enemy hands and both libraries supply only counts. Current printed or effective characteristics and a subset of keywords supplement card identity. Strategic diagnostics such as apparent unblocked lethal and unfavorable trades approximate the board from visible power and toughness. They ignore some restrictions and possible responses and never enter rewards.


## Review commands

The following commands assume the shell variables above. For the archived run, R is target/scratch-selfplay-v1/run01. Use the repository scripts in spellbench. Copies in individual run directories are historical snapshots. The panel command stops after evaluation. It reads completed opponent summaries and can resume unfinished chunked matches. A single invocation of train stops at the next review point. To stop at the end of a batch, create the PAUSE file in the active run directory. An evaluation also observes that file between chunks.

```sh
"$PY" -Bu "$P/scratch.py" panel "$R" --checkpoint 10000 --workers 8
"$PY" -Bu "$P/scratch_probes.py" "$R" 0 1000 5000 10000
"$PY" -Bu "$P/scratch.py" report "$R"
"$PY" -B "$P/compare_transformer.py" "$R/dev/5000-random-256/raw.jsonl" "$R/dev/10000-random-256/raw.jsonl"
```

To reproduce the conditional experiment from the 10k parent, use fresh B and M paths. The combat branch adds a learned comparison of the selected creature and visible opposing creatures. Its last layer starts at zero. The parent policy and value initially remain identical. The control consumes the recorded schedule independently of how many optimizer minibatches ran. Each branch uses its own newer historical snapshots if chosen. The shared 10k parent, earlier snapshots, fixture, deal seeds, seat assignments and checkpoint numbers are held fixed. The control directory is a sibling on the same filesystem. Hard links refer only to immutable files.

```sh
B=$W/new-combat
M=$W/new-control
"$PY" -B "$P/scratch_combat.py" "$R" "$B" --checkpoint 10000
nice -n 12 "$PY" -Bu "$P/scratch.py" train "$B" --limit 12000 --device mps
"$PY" -B "$P/scratch_control.py" "$R" "$B" "$M" --checkpoint 10000
nice -n 12 "$PY" -Bu "$P/scratch.py" train "$M" --limit 12000 --device mps
mkdir "$B/matched"
ln "$M/12000.pt" "$B/matched/12000.pt"
"$PY" -Bu "$P/scratch.py" eval "$B" --checkpoint 12000 --opponent matched --count 256
for D in "$B" "$M"; do
  "$PY" -Bu "$P/scratch_probes.py" "$D" 11000 12000
  "$PY" -Bu "$P/scratch.py" eval "$D" --checkpoint 12000 --opponent ui --workers 5 --count 64
done
```

Every benchmark count is individual games. Training and evaluation use even seeds to preserve assigned deck order. The independent validation probe population comes from uniform play on 64 more deals. Combat categories use visible characteristics, not an oracle for optimal play. In particular, the bad-trade filter requires a creature with no tracked keywords facing an untapped enemy creature without tracked keywords that could survive its damage and deal lethal damage back. Untracked restrictions, auras, additional attackers and possible responses may change optimal play. The probe labels are for analysis only.

## Archive

Start with the revision recorded in config.json and the existing prepared fixtures. From a clean checkout, apply ai-duel.patch once with git apply and copy the files in the archive's spellbench directory into the example's spellbench directory. The other source.diff files record earlier versions and should not also be applied. Build the binary with the commands above. For a restored run in a new directory copy actor from the build, pilot.json from target/belief and the archived pool, metadata, checkpoints and logs. Copy the desired named checkpoint as latest.pt in that new directory, retaining its original named file. Only resume from a checkpoint that has the preceding historical files. The archived quick compiler script is specific to the original machine's Cargo cache. Prefer the locked release build for other machines.

The UI baseline uses the direct v115 pilot, the IronSmith search controller, confirmation 4, competitive opening, diverse-deep.bin, diverse-reader.bin and card-value-tuned.json. Scratch training skips loading pilot and value parameters. It uses ordinary automatic mana payment, excludes separate mana-floating actions and does not learn arbitrary payment plans. The adapter targets the eight single-face decks. Complex private choices, untracked keywords, opponent reveal memory and arbitrary multi-requirement targeting remain limitations. The scratch socket retains the original one-byte response, so indices above 254 are unsupported. An unsupported action must fail visibly rather than be trained as an override.

