# IronSmith Ace

Choose **IronSmith Ace** in Play or call `enableDuelAi(seat, "ace")`. The UI defaults to Basilisk. Both run locally, using the decklists supplied at match start. Neither needs the external engine, an inference server or any downloaded model at runtime.

See [match results and limitations](RESULTS.md) for separate IronSmith and external-engine tests.

For the full two-network port, choose [Basilisk](ENSEMBLE.md)
or call `enableDuelAi(seat, "basilisk")`.

## How it plays

Ace keeps v115 as the move it must beat. It also considers activations, holding spells and casts on an empty opposing board. A compact table distilled from Basilisk 3 orders these alternatives by card, timing and whether an opponent is on the stack. The prior can shift a nonterminal comparison by at most five percentage points. The evaluator blends Guide Long (65%) with an actor-relative model (35%) trained on Pauper games. It uses both boards and life totals, hand sizes, and the acting seat's hand. Unknown cards retain the generic features.

The first sampled deal screens the alternatives. At most two ranked lines get a second comparison and one gets a third. Each line sees the same draws and opposing hand as its reference within each comparison. Reversals count twice against the average gain. Ace needs at least two samples, 0.024 net gain and at most 0.025 mean downside. A large gain can end the comparison after two samples. It keeps the pilot when replay fails or the budget runs out. As with Guide Long, decisions are limited to 144 probes per game. The number and cost of simulations within a probe can differ.

A line can include a spell and its target or a whole attack declaration. Every subsequent move is conditional on the actual menu, pilot choice and visible fingerprint matching the simulation. The normal engine validates declarations.

One combat exception bypasses the score margin. When sending everyone appears to deal lethal damage through ordinary single blocks and the pilot could fall short, Ace checks that declaration in two sampled games. Both must end in a win this turn. The initial estimate treats every untapped opposing creature as able to stop one attacker. The game engine resolves actual abilities and responses during replay. A defender who plays differently can still find a way out.

## Run the IronSmith comparison

Use Python 3.11+ and a checkout with the usual Scryfall `cards.json`. Start at the repository root. Set `KERNEL` to a checkout of [mtg-kernel](https://github.com/jackmaiorino/mtg-kernel/tree/3ba38e97c10cdd84b842cdabc8ac2609b7922f79) at that revision. The deck pool comes from its Pauper mainboards.

```sh
AI="$PWD/crates/ironsmith-engine/examples/ai_duel"
LAB="$AI/spellbench"
RUN=$(mktemp -d)
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
DUEL="$PWD/target/release/examples/ai_duel"
PYTHONPATH="$AI" python3 -c 'from study_checkpoint import reconstruct, Path, json; print(json.dumps(reconstruct(Path("crates/ironsmith-duel-ai"), 115)))' > "$RUN/v115.json"
python3 "$LAB/pool.py" "$KERNEL" cards.json "$DUEL" "$RUN/pool.json"
python3 "$LAB/duels.py" "$RUN/iron" --binary "$DUEL" --pool "$RUN/pool.json" --v115 "$RUN/v115.json" --opponents guide-long
python3 "$LAB/duels.py" "$RUN/iron" --export "$RUN/iron.tsv"
python3 "$LAB/duels.py" "$RUN/iron.tsv"
python3 "$LAB/test_duels.py"
cargo test -p ironsmith-duel-ai --test guide_long
```

The native runner uses the same Rust search as the browser and the offline duel loop. It strictly compiles both faces of linked cards. Verify the pool reports all eight decks before comparing runs. The loop deals seven, uses the mainboards only, and starts seat zero. One round covers all 64 ordered deck pairs including mirrors, with two games per deal. Only controllers swap. Omit `--opponents` to also face v115 and the four direct Forge profiles. Use `--workers`, `--timeout` (seconds per game averaged over the batch), `--first` (even), `--rounds` or `--limit` (pairs per opponent) to size a run.

The driver pins the schedule and input hashes and resumes missing pairs. To retry only timeouts once in IronSmith, repeat the original command with `--retry-timeouts 810`. This leaves completed games untouched and skips pairs with a hard error. Use a new results directory for any change to the policy, binary, schedule or pool. It retains error records and excludes both games of an incomplete pair from the score. A draw earns half a point. Intervals resample whole deals. Constant paired results have no useful bootstrap interval. Do not interpret a short run, a high exclusion count, or multiple rounds of tuning on the same deals as evidence of a reliable advantage.

## Rebuild the learned inputs

Use Node 22+ and NumPy. Put the two spectator assets from [web-engine-basilisk3-v1](https://github.com/jackmaiorino/mtg-kernel/releases/tag/web-engine-basilisk3-v1), `engine.wasm.gz` and `basilisk-3.bin`, in `$ASSETS`. The script verifies both hashes. The timing run takes the relative probability of an offered cast or activation versus pass in the displayed top five. It requires twelve observations and adds two pseudo-counts per side. Its 1,024 games start at seed 2,836,000.

```sh
node "$LAB/timing.mjs" "$KERNEL" "$ASSETS" "$RUN/ace-timing.json"
node "$LAB/timing.mjs" "$KERNEL" "$ASSETS" "$RUN/outcomes.jsonl" --outcomes
python3 "$LAB/distill.py" "$RUN/outcomes.jsonl" "$RUN/ace-value.json"
```

The outcome run starts at seed 6,282,000. It records at most one non-forced decision per player per turn on an empty stack, discarding hidden opposing identities. The final 64 games form the validation rotation. The model is a ridge-regularized logistic regression with separate field and hand coefficients per sufficiently frequent card. Compare the outputs with `$AI/cantrip/ace-{timing,value}.json` before replacing either file. Retrain and retest after changing model features.

## Optional native sparring lab

The [public Windows player](https://github.com/jackmaiorino/spellbench/releases/tag/play-v1.2.1) supplies four trained checkpoints. Set `ZIP` to its `Basilisk-Windows-x64.zip`. No bundled executables are run. The preparation script verifies the release and tensor hashes and uses a synthetic inference envelope like the upstream browser loader to target the current card database. It exports no optimizer state. It adds a small wrapper in an isolated archive of the pinned engine so the runner can use its own future-chance hidden-state sampler.

```sh
python3 "$LAB/prepare.py" "$KERNEL" "$ZIP" "$RUN/native"
cd "$RUN/native"
cargo build --release
python3 "$LAB/teachers.py" target/release/ace-lab "$RUN/teachers.jsonl" 32
python3 "$LAB/distill.py" "$RUN/teachers.jsonl" "$RUN/experimental-value.json"
python3 "$LAB/duels.py" "$RUN/field" --binary target/release/ace-lab --timeout 60 --opponents basilisk-3 basilisk-4 chains-a-c4-u1048576 oh2-r2s1-b512-argmax oh2-r2s1-b512 heuristic uniform
python3 "$LAB/duels.py" "$RUN/confirmation" --binary target/release/ace-lab --timeout 60 --rounds 3 --first 5964000 --opponents basilisk-3 basilisk-4
```

The optional four-teacher fit blends 70% neural estimates with 30% outcomes. The runner embeds the model present at preparation time. To benchmark a new fit in the lab, copy it to `src/ace-value.json`, rebuild and use a new results directory.

The external adapter uses the same evidence rule and value features with a different move policy and rollout horizon. It pools Basilisk 4 and 3 logits (80/20) on the kernel's own legal menus. Its opponents are the imported policies, an argmax variant and local baseline policies. This is an unrated local experiment. It cannot establish a [Spellbench ranking](https://github.com/jackmaiorino/spellbench/blob/ce322650d6fcb8dfa0ae44c7138c7d6cbcfaea70/benchmarks/pauper-ladder-v3/snapshots/2026-11-26/LEADERBOARD.md) or the browser player's win rate against that field.
