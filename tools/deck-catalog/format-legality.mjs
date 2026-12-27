import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { formatIllegalCards } from "../../web/ui/src/lib/relay/format-legality.js";

// The lobby's card-legality catalog, rebuilt from Scryfall's cards.json by
// web/ui/scripts/build-format-catalog.mjs; it carries every format's banlist.
export const FORMAT_CATALOG_PATH = fileURLToPath(
  new URL("../../web/ui/src/lib/relay/format-catalog.generated.json", import.meta.url),
);

// `null` when the catalog has not been generated; callers then skip the check.
export async function loadFormatLegality(path = FORMAT_CATALOG_PATH) {
  try {
    const data = JSON.parse(await readFile(path, "utf8"));
    return data?.cards ? data : null;
  } catch (error) {
    if (error.code === "ENOENT") return null;
    throw error;
  }
}

// Main-deck and commander cards the deck's format bans or does not allow.
// Sideboard cards are left out: the lobby drops illegal ones and keeps the deck.
export function deckIllegalCards(deck, format, data) {
  if (!data) return [];
  return formatIllegalCards(
    format,
    (deck?.mainboard || []).map((card) => card.name),
    (deck?.commander || []).map((card) => card.name),
    data,
  );
}
