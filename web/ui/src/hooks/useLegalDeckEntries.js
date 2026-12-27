import { useEffect, useMemo, useState } from "react";
import { loadCatalogDeckDetail } from "../lib/catalog-client.js";
import { deckCatalogEntryToLobbyTexts } from "../lib/deck-catalog-import.js";
import { splitSavedLobbyDeck } from "../lib/decklists.js";
import { prepareFormatDeck } from "../lib/prepare-format-deck.js";
import { loadFormatCatalog } from "../lib/relay/format-legality.js";

// A whole result list re-renders per publish; coalesce progress updates.
const PUBLISH_INTERVAL_MS = 100;
// Checked entries, per format and unreleased setting. Filters, sorting and
// reopening the lobby hand back the same entry objects in a new order; none of
// them changes a deck's legality, so none of them should check it again.
const checkedEntries = new Map();
function checkCache(format, allowUnreleased) {
  const key = `${format}|${allowUnreleased ? 1 : 0}`;
  if (!checkedEntries.has(key)) checkedEntries.set(key, new WeakMap());
  return checkedEntries.get(key);
}

// Check full lists, not historical format labels or index card-name summaries.
export default function useLegalDeckEntries(entries, format, allowUnreleased, limit = Infinity) {
  const [result, setResult] = useState(null);
  // Never blank and remount a whole page of rows just to rediscover cached
  // results after a sort or keystroke. Stop at the first unknown entry so
  // slow responses cannot insert a row above the deck being clicked.
  const prefix = useMemo(() => {
    if (!format) return null;
    const cache = checkCache(format, allowUnreleased);
    const legal = new Map();
    let count = 0;
    while (count < entries.length && legal.size < limit) {
      const entry = entries[count];
      const known = cache.get(entry);
      if (!known) break;
      if (known.prepared) legal.set(entry, known.merged);
      count++;
    }
    return { count, legal, checking: count < entries.length && legal.size < limit, error: "" };
  }, [entries, format, allowUnreleased, limit]);

  useEffect(() => {
    if (!prefix?.checking) return;
    let active = true;
    async function check() {
      const legal = new Map(prefix.legal);
      let error = "";
      let published = prefix.count;
      const completed = new Map();
      const cache = checkCache(format, allowUnreleased);
      let shown = published;
      let timer = null;
      const flush = () => {
        timer = null;
        if (!active || published === shown) return;
        shown = published;
        setResult({ prefix, legal: new Map(legal), error, checking: published < entries.length });
      };
      const publish = () => {
        if (!active) return;
        while (completed.has(published)) {
          const { entry, prepared, merged, failure } = completed.get(published);
          if (prepared) legal.set(entry, merged ?? { ...entry, ...prepared });
          if (failure) error = failure;
          completed.delete(published++);
        }
        // The first results show at once; later progress in batches.
        if (published !== shown && timer == null) timer = setTimeout(flush, shown === 0 ? 0 : PUBLISH_INTERVAL_MS);
      };
      try {
        const data = await loadFormatCatalog();
        let cursor = published;
        await Promise.all(Array.from({ length: Math.min(8, entries.length) }, async () => {
          while (active && cursor < entries.length && legal.size + completed.size < limit) {
            const index = cursor++;
            const entry = entries[index];
            const known = cache.get(entry);
            if (known) {
              completed.set(index, { entry, ...known });
              publish();
              continue;
            }
            try {
              const texts = entry.deckText != null || entry.text != null
                ? { ...splitSavedLobbyDeck(entry.deckText ?? entry.text), ...(entry.commanderText ? { commanderText: entry.commanderText } : {}) }
                : deckCatalogEntryToLobbyTexts(await loadCatalogDeckDetail(entry, { format }));
              if (!active) return;
              // Always derive from the source entry; never feed the previously
              // cleaned list back in, so rule changes can restore removed cards.
              const prepared = prepareFormatDeck(format, texts, data, { allowUnreleased });
              // Keep the merged entry stable so memoized rows keep their props.
              const merged = { ...entry, ...prepared };
              completed.set(index, { entry, prepared, merged });
              if (entry && typeof entry === "object") cache.set(entry, { prepared, merged });
            } catch (cause) {
              // Unavailable lists must not be offered as verified legal decks.
              // A failed request may succeed later, so it is not cached.
              completed.set(index, { entry, failure: cause.message });
            }
            publish();
          }
        }));
      } catch (cause) {
        error = cause.message;
      }
      clearTimeout(timer);
      if (active) setResult({ prefix, legal: new Map(legal), error, checking: false });
    }
    check();
    return () => { active = false; };
  }, [entries, format, allowUnreleased, limit, prefix]);
  if (!format) return { legal: null, checking: false, error: "" };
  // Gate during render: effect cleanup alone is too late to prevent a commit
  // containing results for the previous format or unreleased-card setting.
  return result?.prefix === prefix ? result : prefix;
}
