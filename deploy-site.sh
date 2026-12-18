#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

# Banlists: refresh Scryfall's card list (skipped when already current) and
# rebuild the lobby's card-legality catalog from it. The next ./rebuild-wasm.sh
# picks up any new cards or oracle changes in cards.json for the registry.
python3 scripts/download_scryfall_cards.py --out cards.json
node web/ui/scripts/build-format-catalog.mjs

# Playable decks: download newer tournament decks for every format, then copy
# the catalog into web/ui/public/catalog without decks the banlists now reject.
# sync-all.sh copies the assets even when a format's download falls short, so
# a failed download keeps the decks already saved and the deploy goes on.
tools/deck-catalog/sync-all.sh ||
  echo "[WARN] deck catalog sync did not finish for every format; deploying the decks already saved" >&2

node web/ui/scripts/generate-mtg-keyword-rules.mjs
node --test web/ui/tests/official-keyword-collisions.test.js web/ui/tests/keyword-registry-refresh.test.js scripts/custom-mechanics/keyword-collisions.test.mjs
node web/ui/scripts/card-glint/sync.mjs
node web/ui/scripts/card-glint/prepare.mjs
node scripts/sync-home-frontend.mjs &&
(cd ~/home &&
 git add . &&
 git commit -m "update frontend" &&
 git push)
