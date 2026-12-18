import { useEffect, useState } from "react";
import { loadCatalogDeckDetail } from "../lib/catalog-client.js";
import { deckCatalogEntryToLobbyTexts } from "../lib/deck-catalog-import.js";
import { splitSavedLobbyDeck } from "../lib/decklists.js";
import { prepareFormatDeck } from "../lib/prepare-format-deck.js";
import { loadFormatCatalog } from "../lib/relay/format-legality.js";

const EMPTY = new Map();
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
export default function useLegalDeckEntries(entries, format, allowUnreleased) {
  const [result, setResult] = useState(null);
  useEffect(() => {
    if (!format) return;
    let active = true;
    async function check() {
      const legal = new Map();
      let error = "";
      let published = 0;
      const completed = new Map();
      const cache = checkCache(format, allowUnreleased);
      let shown = 0;
      let timer = null;
      const flush = () => {
        timer = null;
        if (!active || published === shown) return;
        shown = published;
        setResult({ entries, format, allowUnreleased, legal: new Map(legal), error, checking: published < entries.length });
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
      // Already-checked entries settle synchronously, without a request.
      for (let index = 0; index < entries.length; index += 1) {
        const known = entries[index] && typeof entries[index] === "object" ? cache.get(entries[index]) : null;
        if (known) completed.set(index, { entry: entries[index], ...known });
      }
      try {
        const data = await loadFormatCatalog();
        let cursor = 0;
        await Promise.all(Array.from({ length: Math.min(8, entries.length) }, async () => {
          while (active && cursor < entries.length) {
            const index = cursor++;
            const entry = entries[index];
            if (completed.has(index)) { publish(); continue; }
            try {
              const texts = entry.deckText != null || entry.text != null
                ? { ...splitSavedLobbyDeck(entry.deckText ?? entry.text), ...(entry.commanderText ? { commanderText: entry.commanderText } : {}) }
                : deckCatalogEntryToLobbyTexts(await loadCatalogDeckDetail(entry, { format }));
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
      if (active) setResult({ entries, format, allowUnreleased, legal: new Map(legal), error, checking: false });
    }
    check();
    return () => { active = false; };
  }, [entries, format, allowUnreleased]);
  if (!format) return { legal: null, checking: false, error: "" };
  // Gate during render: effect cleanup alone is too late to prevent a commit
  // containing results for the previous format or unreleased-card setting.
  const current = result?.entries === entries && result.format === format && result.allowUnreleased === allowUnreleased;
  return { legal: current ? result.legal : EMPTY, checking: !current || result.checking, error: current ? result.error : "" };
}
