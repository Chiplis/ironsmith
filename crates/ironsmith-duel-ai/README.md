# IronSmith local duel opponent

**IronSmith** is the only AI in **Lobby → Play vs AI** and the in-game
seat menu. Use `enableDuelAi(seat)` from WebAssembly or `Opponent::new(decks)`
from Rust. The game remembers seat control separately from deck choices.

IronSmith searches for [lethal attacks and activation sequences](../ironsmith-engine/examples/ai_duel/spellbench/LETHAL.md),
including chains of sacrifices. It
uses the [Basilisk ensemble](../ironsmith-engine/examples/ai_duel/spellbench/ENSEMBLE.md)
on supported menus and [Ace search](../ironsmith-engine/examples/ai_duel/spellbench/README.md)
to compare alternatives to the v115 pilot on other menus. It samples
hidden cards from the original decklists and the acting player's knowledge.
The comparison bots are available in the offline arena.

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

The tests exercise both seats, payments, attacks, activation chains and
releasing control on reset. `duelAiSearchCounts()` returns probes, scored
branches and search changes for the current game.

After building the frontend, run `node scripts/verify-duel-ai.mjs` from
`web/ui`. Pass the Vite output directory as the first argument if it differs
from `dist`. The [verification script](../../web/ui/scripts/verify-duel-ai.mjs)
checks that the engine referenced by the production worker contains the
current exported weights and matches both the local WebAssembly build and
the public package byte for byte. In Chromium it runs
a duel, re-enables IronSmith and checks that all search counters reset.
It also replays a red-green opening twice on seed `31338` and checks that
the first land and search counts are identical.
