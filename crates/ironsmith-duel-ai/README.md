# Local duel opponent

In **Lobby → Play vs AI**, the default opponent is **Neural · Guide Long**.
Select **Forge · Rules-based** to switch opponents. Both run locally in
the game worker. Calling `enableDuelAi(seat)` also selects Guide Long.
Use `enableDuelAi(seat, "v115")` for the original direct policy.

The guide starts with v115's legal choice. It samples hidden cards from the
original decklists, conditioned on the acting seat's knowledge. For each sample
it compares moves on clones of that same game, including selected follow-up
choices. A change needs a mean improvement of at least 0.032 across two
samples, with neither improvement below −0.01. Terminal outcomes take priority
over the learned estimate. Unsupported or incomplete comparisons retain v115.

The [browser search](../ironsmith-engine/examples/ai_duel/cantrip/guide.rs)
starts at a replayable priority or combat checkpoint. It accepts continuations
only when their menus and position fingerprints match. Its sampler seeds,
checkpoint boundaries, and work limits differ from the research driver.
The [offline results](../ironsmith-engine/examples/ai_duel/cantrip/JEPA-campaign.md)
apply to the frozen research driver. Measure browser playing strength separately.

## Rebuild the embedded weights

Use the training environment and working directory containing `v115.json`,
`names.json`, `texts.json` and the pinned Cantrip dependency. Set `REPO` to
the checkout and `RUN` to the campaign directory with the two checkpoints
and `guide-long/settings.json`.

```sh
src="$REPO/crates/ironsmith-engine/examples/ai_duel/cantrip"
python3 -B "$src/jepa_export_guide.py" "$RUN" "$REPO/crates/ironsmith-duel-ai/guide-long.bin"
```

The exporter verifies the checkpoint hashes and saves four position heads,
three race heads, their PyTorch test scores, and a lookup table of card roles.
The Rust loader checks the reference scores once per worker. The exported
file's SHA-256 is `e3c757aad77a58d880a8fb63b16489b55e00d777f575db7e4b802c301e559d9a`.

## Check the browser build

Rebuild the engine from the repository root, then run the tests in `web/ui`.

```sh
./rebuild-wasm.sh --dev --skip-scryfall-sync
cd web/ui
node --test tests/duel-ai.wasm.test.mjs tests/play-workspace.browser.test.js
```

To check the default opponent separately, run
`node --test --test-name-pattern=guide-long tests/duel-ai.wasm.test.mjs`.
This exercises the implicit default and explicit Guide Long in opposite seats,
then checks that switching back to v115 disables search and resetting the
game releases the seat.

`duelAiSearchCounts()` on the local WASM game returns the number of probes,
scored branches, and decisions changed in the current match. The counts reset
with the opponent and stay zero for the legacy levels.

After building the frontend, run `node scripts/verify-duel-ai.mjs` from
`web/ui`. Pass the Vite output directory as the first argument if it differs
from `dist`. The [verification script](../../web/ui/scripts/verify-duel-ai.mjs)
checks that the engine referenced by the production worker contains the
current exported weights and matches both the local WebAssembly build and
the public package byte for byte. In Chromium it then loads that worker, lets the
default opponent play against a passive
seat, then switches to v115. It checks search activity, casting, payments,
attacks, damage and the reset of all three search counters.

The check also replays a red-green opening twice with seed `31337`.
At the first land decision, the default player chooses Mountain. Switching
to v115 on the same prompt selects Forest. The test dispatches each choice
on its own replay and checks the public battlefield. This demonstrates a
change in play, without assuming which land leads to a better outcome.
