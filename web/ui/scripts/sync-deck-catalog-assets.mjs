import { cp, mkdir, readdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { deckIllegalCards, loadFormatLegality } from "../../../tools/deck-catalog/format-legality.mjs";

const uiRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = path.resolve(uiRoot, "..", "..");
const source = path.join(repoRoot, "catalog");
const destination = path.join(uiRoot, "public", "catalog");
// Synchronizer bookkeeping, including a card-metadata cache that grows with
// every deck ever imported. The browser never reads it, so it stays out of the
// deployed assets.
const stateDirectory = path.join(source, "state");

async function readJson(file) {
  try {
    return JSON.parse(await readFile(file, "utf8"));
  } catch (error) {
    if (error.code === "ENOENT") return null;
    throw error;
  }
}

// The catalog keeps every deck it ever downloaded; the published copy offers
// only decks still legal under the current banlist (format-catalog.generated.json,
// refreshed from Scryfall). An unban therefore restores decks on the next sync.
async function removeBannedDecks(root) {
  const legality = await loadFormatLegality();
  if (!legality) {
    console.log("No format legality catalog found; deck catalog assets are not checked against banlists.");
    return;
  }
  for (const entry of await readdir(root, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const format = entry.name;
    const formatDir = path.join(root, format);
    const index = await readJson(path.join(formatDir, "index.json"));
    if (!Array.isArray(index?.decks)) continue;
    const removed = new Set();
    const bannedCounts = new Map();
    for (const deck of index.decks) {
      if (!deck?.detail) continue;
      const detail = await readJson(path.join(formatDir, deck.detail));
      const illegal = detail ? deckIllegalCards(detail, format, legality) : [];
      if (!illegal.length) continue;
      removed.add(deck.id);
      await rm(path.join(formatDir, deck.detail), { force: true });
      for (const card of illegal) bannedCounts.set(card.name, (bannedCounts.get(card.name) || 0) + 1);
    }
    if (!removed.size) continue;
    index.decks = index.decks.filter((deck) => !removed.has(deck.id));
    await writeFile(path.join(formatDir, "index.json"), JSON.stringify(index));
    const searchIndexPath = path.join(formatDir, "search-index.json");
    const searchIndex = await readJson(searchIndexPath);
    if (searchIndex?.tokens) {
      searchIndex.tokens = Object.fromEntries(Object.entries(searchIndex.tokens)
        .map(([token, ids]) => [token, ids.filter((id) => !removed.has(id))])
        .filter(([, ids]) => ids.length));
      await writeFile(searchIndexPath, JSON.stringify(searchIndex));
    }
    const top = [...bannedCounts].sort((a, b) => b[1] - a[1]).slice(0, 5).map(([name, count]) => `${name} (${count})`);
    console.log(`${format}: left out ${removed.size} deck(s) with banned or illegal cards [${top.join(", ")}]; ${index.decks.length} remain.`);
  }
}

async function isDirectory(target) {
  try {
    return (await stat(target)).isDirectory();
  } catch (error) {
    if (error.code === "ENOENT") return false;
    throw error;
  }
}

// The catalog is generated, never committed, so a clean checkout has no
// catalog/ directory. Builds must still succeed: the deck browser reports the
// missing catalog itself and every other feature is unaffected.
if (!await isDirectory(source)) {
  await rm(destination, { recursive: true, force: true });
  console.log("No catalog/ directory found; skipping deck catalog assets. Run tools/deck-catalog/sync.mjs to generate one.");
} else {
  await mkdir(path.dirname(destination), { recursive: true });
  await rm(destination, { recursive: true, force: true });
  await cp(source, destination, {
    recursive: true,
    filter: (entry) => entry !== stateDirectory && !entry.startsWith(`${stateDirectory}${path.sep}`)
      && path.basename(entry) !== ".DS_Store",
  });
  await removeBannedDecks(destination);
  console.log(`Deck catalog assets copied to ${path.relative(repoRoot, destination)}`);
}
